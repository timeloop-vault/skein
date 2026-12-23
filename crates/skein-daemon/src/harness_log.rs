//! The Tauri-free half of the `harness_events` / `harness_actions` log
//! commands: the context-size query and its wire shape.

use std::collections::HashMap;
use std::hash::BuildHasher;

use crate::db::{Database, LatestTurnCost};

/// A harness's current context size: what the model was handed on the
/// latest turn's last API response (#368). Not a cost, not a sum.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessContextSize {
    pub harness_id: String,
    pub tokens: u64,
    /// Epoch ms of the source row. 0 for opencode rows.
    pub timestamp_ms: i64,
    /// The model of the harness's last turn (#342), as the tool names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// [`Self::model`] as `skein_harness::pricing::short_name` shows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_short: Option<String>,
}

/// The model of one harness's last turn. `row` is its newest `turn_cost`
/// row, which says what kind of harness it is; the model itself can come
/// from an older one. `session_id` is the record's current session.
fn model_of(
    db: &Database,
    row: &LatestTurnCost,
    session_id: Option<&str>,
) -> Result<Option<String>, String> {
    match row.harness_kind.as_deref() {
        // A row from before the kind column (#538) is filtered in the query.
        Some("claude") | None => db.latest_claude_model(&row.harness_id),
        Some("opencode") => match session_id {
            Some(session_id) => db.latest_opencode_model(&row.harness_id, session_id),
            None => Ok(None),
        },
        Some(_) => Ok(None),
    }
}

/// Context tokens of one `turn_cost` row, by the harness kind that wrote
/// it. Only Claude (`usage`, the terminal response's own) and opencode v1
/// (`tokens`, per step) qualify; Hermes writes a cumulative delta and any
/// other kind is not a source. A row from before the kind column (#538)
/// is guessed from its payload shape.
pub(crate) fn context_tokens_of(row: &LatestTurnCost) -> Option<u64> {
    let payload: serde_json::Value = serde_json::from_str(&row.payload).ok()?;
    let claude = || {
        payload
            .get("usage")
            .and_then(skein_harness::claude::context_tokens)
    };
    let opencode = || {
        payload
            .get("tokens")
            .and_then(skein_harness::opencode::context_tokens)
    };
    match row.harness_kind.as_deref() {
        Some("claude") => claude(),
        Some("opencode") => opencode(),
        Some(_) => None,
        None => claude().or_else(opencode),
    }
}

/// The newest `turn_cost` row of each harness that yields a context size,
/// with that size. No model is looked up.
///
/// # Errors
/// The database error, flattened to a string.
pub(crate) fn context_tokens(
    db: &Database,
    harness_ids: &[String],
) -> Result<Vec<(LatestTurnCost, u64)>, String> {
    let rows = db.latest_turn_costs(harness_ids)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| context_tokens_of(&row).map(|tokens| (row, tokens)))
        .collect())
}

/// `session_ids` maps a harness id to its record's current session id,
/// which the opencode model is read from.
///
/// # Errors
/// The database error, flattened to a string.
pub fn context_sizes<S: BuildHasher>(
    db: &Database,
    harness_ids: &[String],
    session_ids: &HashMap<String, String, S>,
) -> Result<Vec<HarnessContextSize>, String> {
    let mut out = Vec::new();
    for (row, tokens) in context_tokens(db, harness_ids)? {
        let session_id = session_ids.get(&row.harness_id).map(String::as_str);
        let model = model_of(db, &row, session_id)?;
        out.push(HarnessContextSize {
            tokens,
            timestamp_ms: row.timestamp_ms,
            model_short: model.as_deref().map(skein_harness::pricing::short_name),
            model,
            harness_id: row.harness_id,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::fresh_db;

    fn put(db: &Database, h: &str, ts: i64, kind: Option<&str>, payload: &str) {
        db.record_harness_action(h, "r1", ts, "turn_cost", payload, None, kind)
            .unwrap();
    }

    #[test]
    fn sizes_use_newest_row_per_kind_and_skip_unusable_harnesses() {
        let (_dir, db) = fresh_db();
        put(
            &db,
            "c",
            5,
            Some("claude"),
            r#"{"usage":{"input_tokens":1}}"#,
        );
        put(
            &db,
            "c",
            9,
            Some("claude"),
            r#"{"usage":{"input_tokens":2,"cache_read_input_tokens":30,"cache_creation_input_tokens":4}}"#,
        );
        // opencode: timestamps all 0, so id order decides.
        put(&db, "o", 0, Some("opencode"), r#"{"tokens":{"input":900}}"#);
        put(
            &db,
            "o",
            0,
            Some("opencode"),
            r#"{"tokens":{"input":1,"cache":{"read":10,"write":5}}}"#,
        );
        put(
            &db,
            "h",
            7,
            Some("hermes"),
            r#"{"usage":{"input_tokens":50}}"#,
        );
        put(&db, "old", 3, None, r#"{"usage":{"input_tokens":8}}"#);
        db.record_harness_action("c", "r1", 99, "tool_call", "{}", None, Some("claude"))
            .unwrap();
        let ids: Vec<String> = ["c", "o", "h", "old", "none"].map(String::from).to_vec();
        let got = context_sizes(&db, &ids, &HashMap::new()).unwrap();
        let sizes: Vec<_> = got
            .iter()
            .map(|s| (s.harness_id.as_str(), s.tokens, s.timestamp_ms))
            .collect();
        assert_eq!(sizes, vec![("c", 36, 9), ("o", 16, 0), ("old", 8, 3)]);
    }

    #[test]
    fn opencode_v2_turn_cost_payload_is_read() {
        let (_dir, db) = fresh_db();
        // The v2 extraction's own payload shape, newest by timestamp (#678).
        put(
            &db,
            "v2",
            1_795_006_725_929,
            Some("opencode"),
            r#"{"reason":"stop","tokens":{"input":100,"output":7,"reasoning":3,"cache":{"read":20,"write":5}},"cost":0.01}"#,
        );
        let got = context_sizes(&db, &["v2".to_owned()], &HashMap::new()).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].tokens, 125);
        assert_eq!(got[0].timestamp_ms, 1_795_006_725_929);
    }
}
