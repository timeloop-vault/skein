//! v1 cost rows across the live path and the attach backfill (#1117).

use rusqlite::Connection;
use serde_json::{Value, json};

use super::backfill::backfill_from_conn;
use super::*;
use crate::db::test_support::fresh_db;
use crate::db::{Database, HarnessAction};

fn step(cost: f64) -> Value {
    json!({
        "type": "step-finish", "reason": "stop", "cost": cost,
        "snapshot": "snap", "tokens": {"input": 1, "output": 2},
    })
}

fn live_event(part_id: &str, time: Option<i64>) -> Value {
    let mut part = step(0.012_345_600_000_000_001);
    part["id"] = json!(part_id);
    part["sessionID"] = json!("ses_A");
    let mut event = json!({"type": "message.part.updated", "properties": {"part": part}});
    if let Some(t) = time {
        event["properties"]["time"] = json!(t);
    }
    event
}

fn opencode_db(parts: &[(&str, i64, Value)]) -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE part (id TEXT, message_id TEXT, session_id TEXT, time_created INTEGER, data TEXT);",
    )
    .unwrap();
    for (id, at, data) in parts {
        conn.execute(
            "INSERT INTO part VALUES (?1, 'm1', 'ses_A', ?2, ?3)",
            rusqlite::params![id, at, data.to_string()],
        )
        .unwrap();
    }
    conn
}

fn record(db: &Database, action: &ExtractedAction) {
    db.record_harness_action(
        "h1",
        "r1",
        action.timestamp_ms,
        action.kind,
        &action.payload,
        action.source.as_deref(),
        Some("opencode"),
    )
    .unwrap();
}

/// A row as written before #1117 by the live path.
fn record_legacy(db: &Database, cost: f64) {
    let payload = json!({
        "reason": "stop", "tokens": {"input": 1, "output": 2},
        "cost": cost, "snapshot": "snap",
    });
    db.record_harness_action(
        "h1",
        "r1",
        0,
        action_kind::TURN_COST,
        &payload.to_string(),
        None,
        Some("opencode"),
    )
    .unwrap();
}

fn backfill(db: &Database, conn: &Connection) -> usize {
    backfill_from_conn(conn, "ses_A", "h1", "r1", db)
}

fn rows(db: &Database) -> Vec<HarnessAction> {
    db.recent_harness_actions_by_harness("h1", -1, 100).unwrap()
}

#[test]
fn live_step_takes_the_event_time_and_part_id() {
    let actions = extract_from_sse_at(
        &live_event("prt_1", Some(5_000)),
        &mut ModelTracker::default(),
        9_000,
    );
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].timestamp_ms, 5_000);
    assert_eq!(actions[0].source.as_deref(), Some("prt_1"));
}

#[test]
fn live_step_without_an_event_time_is_dated_now() {
    let event = live_event("prt_1", None);
    let actions = extract_from_sse_at(&event, &mut ModelTracker::default(), 9_000);
    assert_eq!(actions[0].timestamp_ms, 9_000);
    let real = extract_from_sse(&event, &mut ModelTracker::default());
    assert!(real[0].timestamp_ms > 0);
}

#[test]
fn a_step_stored_live_is_not_backfilled_again() {
    let (_dir, db) = fresh_db();
    for action in extract_from_sse(
        &live_event("prt_1", Some(5_000)),
        &mut ModelTracker::default(),
    ) {
        record(&db, &action);
    }
    let conn = opencode_db(&[("prt_1", 6_000, step(0.012_345_600_000_000_001))]);
    assert_eq!(backfill(&db, &conn), 0);
    assert_eq!(rows(&db).len(), 1);
}

#[test]
fn a_backfilled_step_carries_part_id_and_creation_time() {
    let (_dir, db) = fresh_db();
    let conn = opencode_db(&[("prt_1", 6_000, step(0.5))]);
    assert_eq!(backfill(&db, &conn), 1);
    assert_eq!(backfill(&db, &conn), 0);
    let got = rows(&db);
    assert_eq!(got[0].timestamp_ms, 6_000);
    assert_eq!(got[0].source.as_deref(), Some("prt_1"));
}

#[test]
fn a_legacy_undated_row_is_not_stored_again() {
    let (_dir, db) = fresh_db();
    record_legacy(&db, 0.012_345_600_000_000_001);
    let conn = opencode_db(&[("prt_1", 6_000, step(0.012_345_600_000_000_001))]);
    assert_eq!(backfill(&db, &conn), 0);
    assert_eq!(rows(&db).len(), 1);
}

#[test]
fn one_legacy_row_stands_for_one_of_two_identical_steps() {
    let (_dir, db) = fresh_db();
    record_legacy(&db, 0.5);
    let conn = opencode_db(&[("prt_1", 6_000, step(0.5)), ("prt_2", 7_000, step(0.5))]);
    assert_eq!(backfill(&db, &conn), 1);
    assert_eq!(backfill(&db, &conn), 0);
    let sources: Vec<_> = rows(&db).into_iter().filter_map(|r| r.source).collect();
    assert_eq!(sources, ["prt_2"]);
}

#[test]
fn a_legacy_row_of_another_session_does_not_claim_a_step() {
    let (_dir, db) = fresh_db();
    let payload = json!({
        "reason": "stop", "tokens": {"input": 1, "output": 2},
        "cost": 0.5, "snapshot": "snap", "session_id": "ses_B",
    });
    db.record_harness_action(
        "h1",
        "r1",
        0,
        action_kind::TURN_COST,
        &payload.to_string(),
        None,
        Some("opencode"),
    )
    .unwrap();
    let conn = opencode_db(&[("prt_1", 6_000, step(0.5))]);
    assert_eq!(backfill(&db, &conn), 1);
}

#[test]
fn a_missed_step_older_than_the_newest_row_is_backfilled() {
    let (_dir, db) = fresh_db();
    for action in extract_from_sse(
        &live_event("prt_2", Some(9_000)),
        &mut ModelTracker::default(),
    ) {
        record(&db, &action);
    }
    let conn = opencode_db(&[("prt_1", 6_000, step(0.5))]);
    assert_eq!(backfill(&db, &conn), 1);
}

#[test]
fn a_newer_cost_row_does_not_hide_other_kinds() {
    let (_dir, db) = fresh_db();
    db.record_harness_action(
        "h1",
        "r1",
        1_000,
        action_kind::TOOL_CALL,
        "{}",
        Some("toolu_0"),
        Some("opencode"),
    )
    .unwrap();
    for action in extract_from_sse(
        &live_event("prt_9", Some(9_000)),
        &mut ModelTracker::default(),
    ) {
        record(&db, &action);
    }
    let tool = |at: i64| {
        json!({
            "type": "tool", "tool": "bash", "callID": format!("toolu_{at}"),
            "state": {"status": "completed", "time": {"start": at, "end": at}},
        })
    };
    // The older one stays behind the watermark, the newer one is stored.
    let conn = opencode_db(&[("prt_a", 500, tool(500)), ("prt_b", 2_000, tool(2_000))]);
    assert_eq!(backfill(&db, &conn), 1);
    assert!(
        rows(&db)
            .iter()
            .any(|r| r.source.as_deref() == Some("toolu_2000"))
    );
}
