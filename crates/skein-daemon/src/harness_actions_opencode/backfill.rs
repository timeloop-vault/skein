//! v1 history → `harness_actions` rows at attach.

use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::model_tracker::{CostOrigin, stored_models};
use super::{extract_from_part, join_prompt_text};
use crate::db::action_kind;

/// Read the opencode `SQLite` DB and extract all actions for a session,
/// persisting any with `timestamp_ms > max_ts` into Skein's DB in one
/// batch insert (#171e — this used to be one `INSERT` per action).
/// Returns the number of actions inserted. Opens the opencode DB
/// read-only so we never contend with opencode's writer lock.
pub fn backfill_from_db(
    session_id: &str,
    harness_id: &str,
    room_id: &str,
    max_ts: i64,
    skein_db: &crate::db::Database,
) -> usize {
    let Some(db_path) = crate::resume::opencode_db_path() else {
        return 0;
    };
    if !db_path.exists() {
        return 0;
    }
    let Ok(conn) = skein_harness::opencode::open_read_only(&db_path) else {
        return 0;
    };
    backfill_from_conn(&conn, session_id, harness_id, room_id, max_ts, skein_db)
}

pub(super) fn backfill_from_conn(
    conn: &Connection,
    session_id: &str,
    harness_id: &str,
    room_id: &str,
    max_ts: i64,
    skein_db: &crate::db::Database,
) -> usize {
    let models = stored_models(conn, session_id);
    let mut rows_to_insert: Vec<crate::db::NewHarnessAction> = Vec::new();
    // Text parts per message id, in part order, for the user prompts below.
    let mut texts_by_message: HashMap<String, Vec<Value>> = HashMap::new();

    // Parts — the main source of tool calls, patches, step-finish.
    let Ok(mut stmt) = conn.prepare(
        "SELECT data, time_created, message_id FROM part \
         WHERE session_id = ?1 \
         ORDER BY time_created, id",
    ) else {
        return 0;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![session_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
        ))
    }) else {
        return 0;
    };
    for row in rows {
        let Ok((data, ts_created, message_id)) = row else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) == Some("text") {
            texts_by_message
                .entry(message_id.clone())
                .or_default()
                .push(value.clone());
        }
        let origin = CostOrigin {
            session_id: Some(session_id.to_owned()),
            model: models.get(&message_id).cloned().unwrap_or_default(),
        };
        let mut actions = Vec::new();
        extract_from_part(&value, &origin, &mut actions);
        for mut action in actions {
            if action.timestamp_ms == 0 {
                action.timestamp_ms = ts_created;
            }
            if action.timestamp_ms <= max_ts {
                continue;
            }
            rows_to_insert.push(crate::db::NewHarnessAction {
                timestamp_ms: action.timestamp_ms,
                kind: action.kind,
                payload: action.payload,
                source: action.source,
            });
        }
    }

    // User-role messages as user_prompt.
    if let Ok(mut msg_stmt) = conn.prepare(
        "SELECT data, time_created, id FROM message \
         WHERE session_id = ?1 \
         ORDER BY time_created, id",
    ) && let Ok(msg_rows) = msg_stmt.query_map(rusqlite::params![session_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
        ))
    }) {
        for row in msg_rows {
            let Ok((data, ts_created, message_id)) = row else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&data) else {
                continue;
            };
            let role = value.get("role").and_then(Value::as_str).unwrap_or("");
            if role != "user" {
                continue;
            }
            if ts_created <= max_ts {
                continue;
            }
            let summary_text = value
                .get("summary")
                .and_then(|s| s.get("diffs"))
                .cloned()
                .unwrap_or(Value::Null);
            let prompt = texts_by_message
                .get(&message_id)
                .and_then(|parts| join_prompt_text(parts));
            let payload = json!({
                "prompt": prompt,
                "summary_diffs": summary_text,
            });
            rows_to_insert.push(crate::db::NewHarnessAction {
                timestamp_ms: ts_created,
                kind: action_kind::USER_PROMPT,
                payload: payload.to_string(),
                source: None,
            });
        }
    }

    match skein_db.record_harness_actions(
        harness_id,
        room_id,
        Some(crate::harness_kind::HarnessKind::Opencode.as_str()),
        &rows_to_insert,
    ) {
        Ok(inserted) => inserted,
        Err(e) => {
            // max_ts didn't advance, so the next attach retries this same batch.
            tracing::warn!(harness_id = %harness_id, rows = rows_to_insert.len(), error = %e,
                "opencode backfill: batch record failed");
            0
        }
    }
}
