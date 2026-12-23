//! v1 history → `harness_actions` rows at attach.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::model_tracker::{CostOrigin, stored_models};
use super::step_key::{step_key, step_session};
use super::{extract_from_part, join_prompt_text};
use crate::db::action_kind;

/// The cost rows a harness already has, by identity and (older rows, no
/// `source`) by content.
struct RecordedSteps {
    sources: HashSet<String>,
    /// Content key and, if the row names one, session.
    unsourced: Vec<([Value; 4], Option<String>)>,
}

impl RecordedSteps {
    fn read(db: &crate::db::Database, harness_id: &str) -> Result<Self, String> {
        let unsourced = db
            .unsourced_turn_cost_payloads(harness_id)?
            .iter()
            .filter_map(|p| serde_json::from_str::<Value>(p).ok())
            .map(|p| (step_key(&p), step_session(&p).map(str::to_owned)))
            .collect();
        Ok(Self {
            sources: db.harness_action_sources(harness_id)?,
            unsourced,
        })
    }

    /// Whether this step is stored already. A content match is used up, so
    /// one row stands for one step only. A row naming another session never
    /// matches.
    fn claim(&mut self, part_id: &str, payload: &str) -> bool {
        if self.sources.contains(part_id) {
            return true;
        }
        let Ok(payload) = serde_json::from_str::<Value>(payload) else {
            return false;
        };
        let key = step_key(&payload);
        let session = step_session(&payload);
        // A row naming this session goes before one naming none.
        let position = |wanted: Option<&str>| {
            self.unsourced
                .iter()
                .position(|(k, s)| *k == key && s.as_deref() == wanted)
        };
        let found = position(session).or_else(|| position(None));
        if let Some(i) = found {
            self.unsourced.swap_remove(i);
        }
        found.is_some()
    }
}

/// Read the opencode `SQLite` DB and extract all actions for a session,
/// persisting the unrecorded ones into Skein's DB in one batch insert
/// (#171e — this used to be one `INSERT` per action). Cost rows are matched
/// one by one (`RecordedSteps`, #1117); every other kind must be newer than
/// the newest non-cost row.
/// Returns the number of actions inserted. Opens the opencode DB
/// read-only so we never contend with opencode's writer lock.
pub fn backfill_from_db(
    session_id: &str,
    harness_id: &str,
    room_id: &str,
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
    backfill_from_conn(&conn, session_id, harness_id, room_id, skein_db)
}

pub(crate) fn backfill_from_conn(
    conn: &Connection,
    session_id: &str,
    harness_id: &str,
    room_id: &str,
    skein_db: &crate::db::Database,
) -> usize {
    // Cost rows stay out: a live one carries a real time and would hide
    // unrecorded rows of other kinds.
    let max_ts = skein_db
        .max_action_ts_excluding_kind(harness_id, action_kind::TURN_COST)
        .unwrap_or(0);
    let mut recorded = match RecordedSteps::read(skein_db, harness_id) {
        Ok(r) => Some(r),
        Err(e) => {
            tracing::warn!(harness_id = %harness_id, error = %e,
                "opencode backfill: recorded rows unreadable, no cost rows stored");
            None
        }
    };
    // Unreadable messages leave the models unknown.
    let models = stored_models(conn, session_id).unwrap_or_default();
    let mut rows_to_insert: Vec<crate::db::NewHarnessAction> = Vec::new();
    // Text parts per message id, in part order, for the user prompts below.
    let mut texts_by_message: HashMap<String, Vec<Value>> = HashMap::new();

    // Parts — the main source of tool calls, patches, step-finish.
    let Ok(mut stmt) = conn.prepare(
        "SELECT data, time_created, message_id, id FROM part \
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
            row.get::<_, String>(3)?,
        ))
    }) else {
        return 0;
    };
    for row in rows {
        let Ok((data, ts_created, message_id, part_id)) = row else {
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
            if action.kind == action_kind::TURN_COST {
                let Some(recorded) = recorded.as_mut() else {
                    continue;
                };
                if recorded.claim(&part_id, &action.payload) {
                    continue;
                }
                action.source = Some(part_id.clone());
            } else if action.timestamp_ms <= max_ts {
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
            // Nothing was recorded, so the next attach retries this same batch.
            tracing::warn!(harness_id = %harness_id, rows = rows_to_insert.len(), error = %e,
                "opencode backfill: batch record failed");
            0
        }
    }
}
