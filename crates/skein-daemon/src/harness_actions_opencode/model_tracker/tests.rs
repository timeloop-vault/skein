use serde_json::{Value, json};

use super::super::backfill::backfill_from_conn;
use super::super::extract_from_sse;
use super::*;
use crate::db::test_support::fresh_db;

fn assistant(id: &str, session: &str, model: &str, provider: &str) -> Value {
    json!({
        "type": "message.updated",
        "properties": {"info": {
            "id": id, "sessionID": session, "role": "assistant",
            "modelID": model, "providerID": provider,
        }}
    })
}

fn step_finish(message: &str, session: &str) -> Value {
    json!({
        "type": "message.part.updated",
        "properties": {"part": {
            "type": "step-finish", "messageID": message, "sessionID": session,
            "reason": "stop", "cost": 0.5, "tokens": {"input": 1},
        }}
    })
}

/// (model, provider, `session_id`) of the one row a step-finish gives.
fn origin(models: &mut ModelTracker, payload: &Value) -> (Value, Value, Value) {
    let rows = extract_from_sse(payload, models);
    assert_eq!(rows.len(), 1);
    let p: Value = serde_json::from_str(&rows[0].payload).unwrap();
    for key in ["model", "provider", "session_id"] {
        assert!(p.get(key).is_some(), "{key} is always present");
    }
    (
        p["model"].clone(),
        p["provider"].clone(),
        p["session_id"].clone(),
    )
}

#[test]
fn step_finish_takes_the_model_of_its_assistant_message() {
    let mut models = ModelTracker::default();
    assert!(extract_from_sse(&assistant("m1", "ses_A", "big", "p1"), &mut models).is_empty());
    assert_eq!(
        origin(&mut models, &step_finish("m1", "ses_A")),
        (json!("big"), json!("p1"), json!("ses_A"))
    );
}

#[test]
fn interleaved_parent_and_child_each_keep_their_own() {
    let mut models = ModelTracker::default();
    extract_from_sse(&assistant("m_p", "ses_parent", "big", "p1"), &mut models);
    extract_from_sse(&assistant("m_c", "ses_child", "small", "p2"), &mut models);
    assert_eq!(
        origin(&mut models, &step_finish("m_p", "ses_parent")),
        (json!("big"), json!("p1"), json!("ses_parent"))
    );
    assert_eq!(
        origin(&mut models, &step_finish("m_c", "ses_child")),
        (json!("small"), json!("p2"), json!("ses_child"))
    );
}

#[test]
fn a_model_switch_applies_from_its_own_message() {
    let mut models = ModelTracker::default();
    extract_from_sse(&assistant("m1", "s", "first", "p"), &mut models);
    assert_eq!(
        origin(&mut models, &step_finish("m1", "s")).0,
        json!("first")
    );
    extract_from_sse(&assistant("m2", "s", "second", "q"), &mut models);
    let (model, provider, _) = origin(&mut models, &step_finish("m2", "s"));
    assert_eq!((model, provider), (json!("second"), json!("q")));
}

#[test]
fn a_message_never_seen_gives_null() {
    let mut models = ModelTracker::default();
    assert_eq!(
        origin(&mut models, &step_finish("m_unseen", "s")),
        (Value::Null, Value::Null, json!("s"))
    );
}

#[test]
fn eviction_drops_only_the_oldest() {
    let mut models = ModelTracker::default();
    for i in 0..MODEL_CAP + 10 {
        models.insert(&format!("m{i}"), ModelRef::default());
        // A repeated update takes no extra place.
        models.insert(&format!("m{i}"), ModelRef::default());
    }
    assert_eq!(models.models.len(), MODEL_CAP);
    assert_eq!(models.order.len(), MODEL_CAP);
    assert!(models.get("m9").is_none());
    assert!(models.get("m10").is_some());
    assert!(models.get(&format!("m{}", MODEL_CAP + 9)).is_some());
}

#[test]
fn backfill_takes_the_model_from_the_message_table() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE part (id TEXT, message_id TEXT, session_id TEXT, time_created INTEGER, data TEXT);",
    )
    .unwrap();
    let message = json!({"role": "assistant", "modelID": "big", "providerID": "p1"});
    conn.execute(
        "INSERT INTO message VALUES ('m1', 'ses_A', 10, ?1)",
        [message.to_string()],
    )
    .unwrap();
    let part = json!({"type": "step-finish", "reason": "stop", "cost": 0.5, "tokens": {}});
    for (id, message_id, at) in [("p1", "m1", 11), ("p2", "m_gone", 12)] {
        conn.execute(
            "INSERT INTO part VALUES (?1, ?2, 'ses_A', ?3, ?4)",
            rusqlite::params![id, message_id, at, part.to_string()],
        )
        .unwrap();
    }
    let (_dir, db) = fresh_db();
    assert_eq!(backfill_from_conn(&conn, "ses_A", "h1", "r1", 0, &db), 2);
    let mut rows = db.recent_harness_actions_by_harness("h1", -1, 10).unwrap();
    rows.sort_by_key(|r| r.timestamp_ms);
    let payloads: Vec<Value> = rows
        .iter()
        .map(|r| serde_json::from_str(&r.payload).unwrap())
        .collect();
    assert_eq!(payloads[0]["model"], "big");
    assert_eq!(payloads[0]["provider"], "p1");
    assert_eq!(payloads[0]["session_id"], "ses_A");
    assert!(payloads[1]["model"].is_null() && payloads[1]["provider"].is_null());
    assert_eq!(payloads[1]["session_id"], "ses_A");
}
