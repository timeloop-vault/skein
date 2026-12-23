//! The pass beside the real live tail: neither writes what the other has.

use std::sync::Arc;

use super::*;
use crate::event_sink::EventSink;
use crate::harness_events_claude::resync_tests::live_tail_for_test;
use crate::harness_events_claude::{ClaudeEventsManager, ProcessFreshness};

struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

fn main_rows() -> [Value; 3] {
    [reply("1", 1), closer(2), reply("2", 3)]
}

fn rooms() -> [Room; 1] {
    [room("r1", &[claude("h1", "s1")])]
}

fn snapshot(rows: &[HarnessAction]) -> Vec<String> {
    rows.iter().map(|r| format!("{r:?}")).collect()
}

#[test]
fn the_pass_adds_only_what_the_live_tail_left_out() {
    let fx = Fx::new();
    let path = fx.session("s1", &main_rows());
    fx.subagent("s1", "a1", "explore", &[sidechain(reply("sub", 4))]);
    live_tail_for_test(&path, &fx.db_path());
    // The main file's last response is still open in the live tail.
    assert_eq!(fx.sources("h1"), ["msg_1", "msg_sub"]);
    let live = snapshot(&fx.usage("h1"));
    fx.subagent("s1", "a2", "explore", &[sidechain(reply("sub2", 5))]);

    assert_eq!(fx.run(&rooms()).rows_written, 2);
    assert_eq!(fx.sources("h1"), ["msg_1", "msg_2", "msg_sub", "msg_sub2"]);
    let after = snapshot(&fx.usage("h1"));
    assert!(live.iter().all(|row| after.contains(row)), "{after:?}");
}

#[test]
fn a_live_attach_after_the_pass_adds_no_duplicates() {
    let fx = Fx::new();
    let path = fx.session("s1", &main_rows());
    fx.subagent("s1", "a1", "explore", &[sidechain(reply("sub", 4))]);
    fx.history("h1", "r1", &main_rows());
    assert_eq!(fx.run(&rooms()).rows_written, 3);
    let rebuilt = snapshot(&fx.usage("h1"));

    let manager = ClaudeEventsManager::new(Arc::clone(&fx.db), Arc::new(NoEvents));
    manager.set_home_for_test(fx.home.path().to_path_buf());
    manager
        .attach(
            "h1".into(),
            "r1".into(),
            "s1",
            "/invented/cwd",
            |_| {},
            ProcessFreshness::default(),
        )
        .unwrap();
    assert_eq!(snapshot(&fx.usage("h1")), rebuilt);
    // And a tail that reads everything again as live rows.
    live_tail_for_test(&path, &fx.db_path());
    assert_eq!(snapshot(&fx.usage("h1")), rebuilt);
}
