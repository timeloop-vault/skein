//! Which harness a transcript's responses go to.

use super::*;
use crate::db::UsageRebuildStatus;

#[test]
fn earlier_and_closed_harness_sessions_are_found_through_stored_sources() {
    let fx = Fx::new();
    let old = [reply("old", 10), closer(11)];
    let new = [reply("new", 100), closer(101)];
    let closed = [reply("closed", 50), closer(51)];
    fx.session("s_old", &old);
    fx.session("s_new", &new);
    fx.session("s_closed", &closed);
    fx.session("s_stranger", &[reply("stranger", 60)]);
    fx.history("h1", "r1", &old);
    fx.history("h1", "r1", &new);
    fx.history("h_closed", "r1", &closed);

    let report = fx.run(&[room("r1", &[claude("h1", "s_new")])]);
    assert_eq!((report.harnesses, report.transcripts), (2, 3));
    assert_eq!(report.rows_written, 3);
    assert_eq!(fx.sources("h1"), ["msg_new", "msg_old"]);
    assert_eq!(fx.sources("h_closed"), ["msg_closed"]);
    assert_eq!(fx.outcome("h_closed").status, UsageRebuildStatus::Rebuilt);
}

#[test]
fn a_transcript_two_harnesses_shared_is_split_by_start_time() {
    let fx = Fx::new();
    let first = [reply("a", 10), closer(11)];
    let second = [reply("b", 200), closer(201)];
    let all: Vec<Value> = first.iter().chain(&second).cloned().collect();
    fx.session("s1", &all);
    // A is closed. B resumed the conversation: its first attach backfilled
    // the old turn with its old timestamp, and its events start later.
    fx.history("a", "r1", &first);
    fx.event("b", "r1", 100);
    fx.history("b", "r1", &all);

    let report = fx.run(&[room("r1", &[claude("b", "s1")])]);
    assert_eq!((report.rows_written, report.incomplete), (2, 0));
    assert_eq!(fx.sources("a"), ["msg_a"]);
    assert_eq!(fx.sources("b"), ["msg_b"]);
    for h in ["a", "b"] {
        let outcome = fx.outcome(h);
        assert_eq!(
            (outcome.status, outcome.missing_turns, outcome.incomplete),
            (UsageRebuildStatus::Rebuilt, 0, false),
            "{h}"
        );
    }
}

#[test]
fn a_response_a_harness_outside_the_pass_has_is_not_written_again() {
    let fx = Fx::new();
    let rows = [reply("1", 10), closer(11)];
    fx.session("s1", &rows);
    fx.history("h1", "r1", &rows);
    // Recorded by a harness of a room that is not stored.
    fx.db
        .record_harness_actions(
            "gone",
            "r_gone",
            Some("claude"),
            &[NewHarnessAction {
                timestamp_ms: at(10),
                kind: action_kind::API_USAGE,
                payload: "{}".into(),
                source: Some("msg_1".into()),
            }],
        )
        .unwrap();
    assert_eq!(fx.run(&[room("r1", &[claude("h1", "s1")])]).rows_written, 0);
    assert!(fx.usage("h1").is_empty());
}
