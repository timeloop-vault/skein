//! The opencode v1 cost repair (#1117). Every id and number is invented.

mod probe;

use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::db::{HarnessAction, action_kind};
use crate::event_sink::EventSink;
use crate::harness_actions_opencode::backfill_from_conn;
use crate::room_store::RoomStore;
use crate::usage_rebuild::UsageRebuild;

struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

struct Fx {
    dir: TempDir,
    db: Arc<Database>,
}

fn step(cost: f64) -> Value {
    json!({
        "type": "step-finish", "reason": "stop", "cost": cost,
        "snapshot": "snap", "tokens": {"input": 1, "output": 2},
    })
}

/// The payload of a row written before #1117.
fn legacy(cost: f64) -> String {
    let mut p = step(cost);
    p.as_object_mut().unwrap().remove("type");
    p.to_string()
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
        Self { dir, db }
    }

    fn store_path(&self) -> PathBuf {
        self.dir.path().join("opencode.db")
    }

    fn store(&self, parts: &[(&str, i64, Value)]) -> PathBuf {
        let conn = Connection::open(self.store_path()).unwrap();
        conn.execute_batch(
            "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
             CREATE TABLE part (id TEXT, message_id TEXT, session_id TEXT, \
                                time_created INTEGER, data TEXT);",
        )
        .unwrap();
        for (id, at, data) in parts {
            conn.execute(
                "INSERT INTO part VALUES (?1, 'm1', 'ses_A', ?2, ?3)",
                rusqlite::params![id, at, data.to_string()],
            )
            .unwrap();
        }
        self.store_path()
    }

    fn row(&self, harness: &str, at: i64, payload: &str, source: Option<&str>, kind: Option<&str>) {
        self.db
            .record_harness_action(
                harness,
                "r1",
                at,
                action_kind::TURN_COST,
                payload,
                source,
                kind,
            )
            .unwrap();
    }

    fn old(&self, at: i64, cost: f64) {
        self.row("h1", at, &legacy(cost), None, Some("opencode"));
    }

    /// `(timestamp_ms, source)` of a harness's rows, oldest row first.
    fn rows_of(&self, harness: &str) -> Vec<(i64, Option<String>)> {
        let mut rows: Vec<HarnessAction> = self
            .db
            .recent_harness_actions_by_harness(harness, -1, 2000)
            .unwrap();
        rows.sort_by_key(|r| r.id);
        rows.into_iter()
            .map(|r| (r.timestamp_ms, r.source))
            .collect()
    }

    fn rows(&self) -> Vec<(i64, Option<String>)> {
        self.rows_of("h1")
    }

    fn payloads(&self) -> Vec<String> {
        let mut rows = self
            .db
            .recent_harness_actions_by_harness("h1", -1, 2000)
            .unwrap();
        rows.sort_by_key(|r| r.id);
        rows.into_iter().map(|r| r.payload).collect()
    }

    fn done(&self) -> bool {
        self.db.opencode_cost_repair_done(VERSION).unwrap()
    }
}

fn linked(at: i64, id: &str) -> (i64, Option<String>) {
    (at, Some(id.to_owned()))
}

#[test]
fn an_undated_row_takes_the_part_id_and_time() {
    let fx = Fx::new();
    fx.row("h1", 0, &legacy(0.012_345_600_000_000_001), None, None);
    let store = fx.store(&[("prt_1", 6_000, step(0.012_345_600_000_000_001))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!(
        report,
        CostRepairReport {
            looked_at: 1,
            dated: 1,
            linked: 1,
            ..CostRepairReport::default()
        }
    );
    assert_eq!(fx.rows(), [linked(6_000, "prt_1")]);
}

#[test]
fn a_dated_row_is_linked_and_keeps_its_time() {
    let fx = Fx::new();
    fx.old(5_000, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.dated), (1, 0));
    assert_eq!(fx.rows(), [linked(5_000, "prt_1")]);
}

/// An assistant message `m1` in the store, which its parts belong to.
fn add_message(store: &std::path::Path, data: &Value) {
    Connection::open(store)
        .unwrap()
        .execute(
            "INSERT INTO message VALUES ('m1', 'ses_A', 1, ?1)",
            [data.to_string()],
        )
        .unwrap();
}

fn assistant() -> Value {
    json!({"role": "assistant", "modelID": "model-x", "providerID": "prov-y"})
}

#[test]
fn the_origin_is_added_and_the_stored_text_survives() {
    let fx = Fx::new();
    let text = r#"{"reason":"stop","tokens":{"input":9007199254740993,"output":2},"cost":0.1234567890123,"snapshot":"snap","extra":1.50}"#;
    fx.row("h1", 0, text, None, Some("opencode"));
    let mut part = step(0.123_456_789_012_3);
    part["tokens"]["input"] = json!(9_007_199_254_740_993_u64);
    let store = fx.store(&[("prt_1", 6_000, part)]);
    add_message(&store, &assistant());
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.modelled), (1, 1));
    let origin = r#","model":"model-x","provider":"prov-y","session_id":"ses_A"}"#;
    assert_eq!(
        fx.payloads(),
        [format!("{}{origin}", text.strip_suffix('}').unwrap())]
    );
}

#[test]
fn a_repaired_payload_equals_the_backfilled_one() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    add_message(&store, &assistant());
    repair(&fx.db, Some(&store)).unwrap();
    let conn = Connection::open(&store).unwrap();
    assert_eq!(backfill_from_conn(&conn, "ses_A", "h2", "r1", &fx.db), 1);
    let fresh = fx
        .db
        .recent_harness_actions_by_harness("h2", -1, 10)
        .unwrap();
    let parse = |p: &str| serde_json::from_str::<Value>(p).unwrap();
    assert_eq!(parse(&fx.payloads()[0]), parse(&fresh[0].payload));
}

#[test]
fn only_missing_or_null_origin_keys_are_filled() {
    let fx = Fx::new();
    let text = r#"{"reason":"stop","tokens":{"input":1,"output":2},"cost":0.5,"snapshot":"snap","model":"kept","provider":null}"#;
    fx.row("h1", 0, text, None, Some("opencode"));
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    add_message(&store, &assistant());
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.modelled), (1, 0));
    assert_eq!(
        fx.payloads(),
        [text.replace("null}", r#""prov-y","session_id":"ses_A"}"#)]
    );
}

#[test]
fn an_unknown_model_stays_null_and_an_unmatched_row_is_untouched() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    fx.old(0, 0.25);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.modelled), (1, 0));
    let payloads = fx.payloads();
    let filled: Value = serde_json::from_str(&payloads[0]).unwrap();
    assert_eq!(filled.get("model"), Some(&Value::Null));
    assert_eq!(filled["session_id"], "ses_A");
    assert_eq!(payloads[1], legacy(0.25));
}

#[test]
fn a_second_run_changes_nothing() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    repair(&fx.db, Some(&store)).unwrap();
    let before = fx.rows();
    assert_eq!(
        repair(&fx.db, Some(&store)).unwrap(),
        CostRepairReport::default()
    );
    assert_eq!(fx.rows(), before);
}

#[test]
fn a_row_without_a_step_stays_undated_and_is_counted() {
    let fx = Fx::new();
    fx.old(0, 0.25);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!(
        (report.looked_at, report.no_match, report.linked),
        (1, 1, 0)
    );
    assert_eq!(fx.rows(), [(0, None)]);
}

#[test]
fn several_steps_are_picked_by_time_only() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    fx.old(6_500, 0.5);
    fx.old(7_000, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5)), ("prt_2", 7_000, step(0.5))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.ambiguous, report.linked), (2, 1));
    assert_eq!(
        fx.rows(),
        [(0, None), (6_500, None), linked(7_000, "prt_2")]
    );
}

#[test]
fn a_row_naming_a_session_matches_only_its_steps() {
    let fx = Fx::new();
    let named = |cost: f64, session: &str| {
        let mut p: Value = serde_json::from_str(&legacy(cost)).unwrap();
        p["session_id"] = json!(session);
        p.to_string()
    };
    // The store's steps all belong to `ses_A`.
    fx.row("h1", 0, &named(0.5, "ses_A"), None, Some("opencode"));
    fx.row("h1", 0, &named(0.75, "ses_gone"), None, Some("opencode"));
    let store = fx.store(&[("prt_1", 6_000, step(0.5)), ("prt_2", 7_000, step(0.75))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.no_match), (1, 1));
    assert_eq!(fx.rows(), [linked(6_000, "prt_1"), (0, None)]);
}

#[test]
fn duplicate_rows_get_one_source_and_are_counted() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    fx.old(6_000, 0.5);
    // A third harness row already holds the other step.
    fx.row("h1", 8_000, &legacy(0.75), Some("prt_2"), Some("opencode"));
    fx.old(0, 0.75);
    let store = fx.store(&[("prt_1", 6_000, step(0.5)), ("prt_2", 8_000, step(0.75))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!((report.linked, report.dated, report.duplicates), (3, 2, 2));
    assert_eq!(
        fx.rows(),
        [
            linked(6_000, "prt_1"),
            linked(6_000, "prt_1"),
            linked(8_000, "prt_2"),
            linked(8_000, "prt_2"),
        ]
    );
}

#[test]
fn other_harnesses_and_newer_rows_are_left_alone() {
    let fx = Fx::new();
    let v1 = legacy(0.5);
    fx.row("claude", 0, &v1, None, Some("claude"));
    fx.row("hermes", 0, &v1, None, Some("hermes"));
    fx.row("v2", 0, &v1, Some("msg_1"), Some("opencode"));
    // Not a v1 payload: no `snapshot`.
    fx.row(
        "unnamed",
        0,
        r#"{"reason":"stop","tokens":{},"cost":0.5}"#,
        None,
        None,
    );
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    let report = repair(&fx.db, Some(&store)).unwrap();
    assert_eq!(report, CostRepairReport::default());
    assert_eq!(fx.rows_of("claude"), [(0, None)]);
    assert_eq!(fx.rows_of("hermes"), [(0, None)]);
    assert_eq!(fx.rows_of("v2"), [linked(0, "msg_1")]);
    assert_eq!(fx.rows_of("unnamed"), [(0, None)]);
}

#[test]
fn more_than_a_batch_is_repaired() {
    let fx = Fx::new();
    let ids: Vec<String> = (0..=BATCH).map(|i| format!("prt_{i}")).collect();
    #[allow(clippy::cast_precision_loss)]
    let parts: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), 6_000, step(i as f64)))
        .collect();
    #[allow(clippy::cast_precision_loss)]
    for i in 0..=BATCH {
        fx.old(0, i as f64);
    }
    let store = fx.store(&parts);
    assert_eq!(repair(&fx.db, Some(&store)).unwrap().dated, BATCH + 1);
}

#[test]
fn a_missing_store_sets_no_marker_and_a_later_run_repairs() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    run_if_due(&fx.db, Some(&fx.store_path()));
    assert!(!fx.done());
    std::fs::write(fx.store_path(), "not a database").unwrap();
    run_if_due(&fx.db, Some(&fx.store_path()));
    assert!(!fx.done());
    std::fs::remove_file(fx.store_path()).unwrap();
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    run_if_due(&fx.db, Some(&store));
    assert!(fx.done());
    assert_eq!(fx.rows(), [linked(6_000, "prt_1")]);
}

#[test]
fn unreadable_messages_leave_the_rows_for_a_later_run() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    Connection::open(&store)
        .unwrap()
        .execute_batch("DROP TABLE message")
        .unwrap();
    run_if_due(&fx.db, Some(&store));
    assert!(!fx.done());
    assert_eq!(fx.rows(), [(0, None)]);
}

#[test]
fn nothing_to_repair_sets_the_marker_without_a_store() {
    let fx = Fx::new();
    run_if_due(&fx.db, None);
    assert!(fx.done());
}

#[test]
fn it_runs_once_even_when_the_rebuild_is_done() {
    let fx = Fx::new();
    fx.db.mark_usage_rebuild_done(u32::MAX, 1).unwrap();
    fx.old(0, 0.5);
    let store = fx.store(&[("prt_1", 6_000, step(0.5))]);
    let rooms = RoomStore::new(Arc::clone(&fx.db), Arc::new(NoEvents));
    let rebuild = UsageRebuild::new(Arc::clone(&fx.db), rooms);
    rebuild.run_once(Some(&store), |_| {});
    assert!(fx.done());
    assert_eq!(fx.rows(), [linked(6_000, "prt_1")]);

    fx.old(0, 0.5);
    rebuild.run_once(Some(&store), |_| {});
    assert_eq!(fx.rows()[1], (0, None));
}

#[test]
fn backfill_stores_nothing_new_after_the_repair() {
    let fx = Fx::new();
    fx.old(0, 0.5);
    fx.old(5_000, 0.75);
    let store = fx.store(&[("prt_1", 6_000, step(0.5)), ("prt_2", 7_000, step(0.75))]);
    repair(&fx.db, Some(&store)).unwrap();
    let conn = Connection::open(&store).unwrap();
    assert_eq!(backfill_from_conn(&conn, "ses_A", "h1", "r1", &fx.db), 0);
    assert_eq!(fx.rows().len(), 2);
}
