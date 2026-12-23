use super::*;
use crate::db::test_support::fresh_db;

fn action(db: &Database, harness: &str, ts: i64, kind: &str, payload: &str, source: &str) {
    action_of(db, harness, ts, kind, payload, source, Some("claude"));
}

fn action_of(
    db: &Database,
    harness: &str,
    ts: i64,
    kind: &str,
    payload: &str,
    source: &str,
    harness_kind: Option<&str>,
) {
    db.record_harness_action(harness, "r1", ts, kind, payload, Some(source), harness_kind)
        .unwrap();
}

fn event(db: &Database, harness: &str, ts: i64) {
    db.record_harness_event(harness, "r1", "idle", "running", ts, false, None)
        .unwrap();
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn set(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn harness_ids_are_distinct_with_their_room() {
    let (_dir, db) = fresh_db();
    let reader = db.usage_reader().unwrap();
    assert_eq!(reader.harness_ids().unwrap(), []);
    for (h, room) in [("h2", "r2"), ("h1", "r1"), ("h2", "r2"), ("h3", "r1")] {
        db.record_harness_action(h, room, 1, "tool_call", "{}", None, None)
            .unwrap();
    }
    let pairs = reader.harness_ids().unwrap();
    let expected =
        [("h1", "r1"), ("h2", "r2"), ("h3", "r1")].map(|(h, r)| (h.to_string(), r.to_string()));
    assert_eq!(pairs, expected);
}

#[test]
fn transcript_sources_take_claude_and_unmarked_turns_and_tools() {
    let (_dir, db) = fresh_db();
    action(&db, "h1", 1, "turn_cost", "{}", "turn");
    action(&db, "h1", 0, "tool_call", "{}", "tool");
    action_of(&db, "h1", 1, "turn_cost", "{}", "old", None);
    action_of(&db, "h1", 1, "turn_cost", "{}", "oc", Some("opencode"));
    action(&db, "h1", 1, "patch", "{}", "patch");
    action(&db, "h2", 1, "turn_cost", "{}", "other");
    db.record_harness_action("h1", "r1", 1, "tool_call", "{}", None, Some("claude"))
        .unwrap();
    let got = db.usage_reader().unwrap().transcript_sources("h1").unwrap();
    assert_eq!(sorted(got), ["old", "tool", "turn"]);
}

#[test]
fn start_ms_is_the_later_of_first_action_and_first_event() {
    let (_dir, db) = fresh_db();
    // Actions only; zero timestamps and api_usage rows do not count.
    action(&db, "a", 0, "turn_cost", "{}", "z");
    action(&db, "a", 5, "api_usage", "{}", "u");
    action(&db, "a", 30, "tool_call", "{}", "t1");
    action(&db, "a", 20, "turn_cost", "{}", "t2");
    // Events only.
    event(&db, "e", 0);
    event(&db, "e", 50);
    event(&db, "e", 40);
    // Both: a backfilled action predates the harness, or the reverse.
    action(&db, "early", 10, "tool_call", "{}", "t");
    event(&db, "early", 100);
    action(&db, "late", 200, "tool_call", "{}", "t");
    event(&db, "late", 100);
    // Neither usable.
    action(&db, "none", 0, "tool_call", "{}", "t");
    action(&db, "none", 7, "api_usage", "{}", "u");
    event(&db, "none", 0);

    let reader = db.usage_reader().unwrap();
    let start = |h: &str| reader.start_ms(h).unwrap();
    assert_eq!(start("a"), Some(20));
    assert_eq!(start("e"), Some(40));
    assert_eq!(start("early"), Some(100));
    assert_eq!(start("late"), Some(200));
    assert_eq!(start("none"), None);
    assert_eq!(start("unknown"), None);
}

#[test]
fn usage_and_turn_reads() {
    let (_dir, db) = fresh_db();
    let req = |r: &str| format!(r#"{{"request_id":"{r}"}}"#);
    action(&db, "h1", 1, "api_usage", &req("req_a"), "msg_a");
    action(&db, "h1", 2, "api_usage", r#"{"request_id":null}"#, "msg_b");
    action(&db, "h2", 2, "api_usage", &req("req_x"), "msg_x");
    action(&db, "h1", 0, "turn_cost", &req("zero"), "s0");
    action(&db, "h1", 10, "turn_cost", &req("req_10"), "s1");
    action_of(&db, "h1", 20, "turn_cost", &req("req_20"), "s2", None);
    action(&db, "h1", 30, "turn_cost", r#"{"request_id":null}"#, "s3");
    action_of(
        &db,
        "h1",
        30,
        "turn_cost",
        r#"{"reason":"stop"}"#,
        "s4",
        Some("opencode"),
    );

    let reader = db.usage_reader().unwrap();
    assert_eq!(
        reader.usage_sources("h1").unwrap(),
        set(&["msg_a", "msg_b"])
    );
    assert_eq!(reader.usage_requests("h1").unwrap(), set(&["req_a"]));
    assert_eq!(
        sorted(reader.turn_requests("h1", 10).unwrap()),
        ["req_10", "req_20"]
    );
    assert_eq!(reader.turn_requests("h1", 0).unwrap().len(), 3);
}

#[test]
fn has_claude_work_needs_a_request_id_key_or_a_claude_tool_call() {
    let (_dir, db) = fresh_db();
    action_of(
        &db,
        "null_id",
        1,
        "turn_cost",
        r#"{"request_id":null}"#,
        "s",
        None,
    );
    action(&db, "tool", 1, "tool_call", "{}", "s");
    action_of(
        &db,
        "oc",
        1,
        "turn_cost",
        r#"{"reason":"stop"}"#,
        "s",
        Some("opencode"),
    );
    action_of(&db, "oc", 1, "tool_call", "{}", "t", Some("opencode"));
    action_of(&db, "unmarked", 1, "tool_call", "{}", "t", None);
    let reader = db.usage_reader().unwrap();
    let has = |h: &str| reader.has_claude_work(h).unwrap();
    assert!(has("null_id"));
    assert!(has("tool"));
    assert!(!has("oc"));
    assert!(!has("unmarked"));
    assert!(!has("unknown"));
}

#[test]
fn reader_sees_later_writes_and_cannot_write() {
    let (_dir, db) = fresh_db();
    let reader = db.usage_reader().unwrap();
    assert_eq!(reader.usage_sources("h1").unwrap(), set(&[]));
    action(&db, "h1", 1, "api_usage", "{}", "msg");
    assert_eq!(reader.usage_sources("h1").unwrap(), set(&["msg"]));
    assert!(
        reader
            .conn
            .execute("DELETE FROM harness_actions", [])
            .is_err()
    );
}

#[test]
fn reader_queries_never_scan() {
    let (_dir, db) = fresh_db();
    let reader = db.usage_reader().unwrap();
    for sql in [
        NEXT_HARNESS_SQL,
        TRANSCRIPT_SOURCES_SQL,
        FIRST_ACTION_SQL,
        FIRST_EVENT_SQL,
        USAGE_SOURCES_SQL,
        TURN_REQUESTS_SQL,
        USAGE_REQUESTS_SQL,
        HAS_CLAUDE_WORK_SQL,
    ] {
        let mut stmt = reader
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let args = vec!["1"; stmt.parameter_count()];
        let plan: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(args), |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let plan = plan.join(" | ");
        assert!(!plan.contains("SCAN harness_"), "{sql}: {plan}");
        assert!(plan.contains("(harness_id"), "{sql}: {plan}");
    }
}

fn row(harness: &str, status: UsageRebuildStatus, incomplete: bool) -> UsageRebuildHarnessRow {
    UsageRebuildHarnessRow {
        harness_id: harness.into(),
        room_id: "r1".into(),
        status,
        missing_turns: 2,
        incomplete,
        checked_ms: 9,
    }
}

#[test]
fn harness_rows_upsert_and_count_the_incomplete() {
    use UsageRebuildStatus as S;
    let (_dir, db) = fresh_db();
    assert_eq!(db.usage_history_incomplete_count().unwrap(), 0);
    let rows = [
        row("h1", S::Rebuilt, false),
        row("h2", S::PartlyMissing, true),
        row("h3", S::TranscriptMissing, true),
        row("h4", S::NoSessionId, true),
        row("h5", S::Unreadable, true),
    ];
    for r in &rows {
        db.save_usage_rebuild_harness(r).unwrap();
    }
    assert_eq!(db.usage_rebuild_harnesses().unwrap(), rows);
    assert_eq!(db.usage_history_incomplete_count().unwrap(), 4);

    let again = row("h2", S::Rebuilt, false);
    db.save_usage_rebuild_harness(&again).unwrap();
    let stored = db.usage_rebuild_harnesses().unwrap();
    assert_eq!(stored.len(), 5);
    assert_eq!(stored[1], again);
    assert_eq!(db.usage_history_incomplete_count().unwrap(), 3);
}

#[test]
fn done_marker_round_trips() {
    let (_dir, db) = fresh_db();
    assert!(!db.usage_rebuild_done(1).unwrap());
    db.mark_usage_rebuild_done(1, 100).unwrap();
    assert!(db.usage_rebuild_done(1).unwrap());
    assert!(!db.usage_rebuild_done(2).unwrap());
    db.mark_usage_rebuild_done(2, 200).unwrap();
    assert!(db.usage_rebuild_done(1).unwrap());
    assert!(db.usage_rebuild_done(2).unwrap());
}
