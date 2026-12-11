//! The client event `StructuredPermissions` emits.

use super::support::*;
use crate::harness_runner::StructuredPermissionSink;
use serde_json::json;

// ---- 8: the client event --------------------------------------------------------------------

#[test]
fn the_client_event_fires_on_open_answer_cancel_and_session_end() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);
    fx.request(json!(3), "Write", None);
    fx.allow(&json!(1)).unwrap();
    fx.perms.cancelled(H, &json!(2));
    assert_eq!(fx.pending_counts(), [1, 2, 3, 2, 1]);

    fx.perms.session_ended(H);
    fx.request(json!(4), "Bash", None);
    assert_eq!(fx.pending_counts(), [1, 2, 3, 2, 1, 0, 1]);
}

#[test]
fn the_client_event_carries_only_the_harness_the_room_and_a_count() {
    let fx = Fx::new();
    let mut p = permission(json!(1), "Bash", None);
    p.title = Some("secret title".to_owned());
    fx.perms.requested(H, p);

    let events = fx.client_events();
    assert_eq!(events.len(), 1);
    let mut keys: Vec<&str> = events[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["harnessId", "pending", "roomId"]);
    assert_eq!(events[0]["harnessId"], H);
    assert_eq!(events[0]["roomId"], ROOM);
    assert_eq!(events[0]["pending"], 1);
    let raw = &fx.events.events()[0].1;
    for leaked in ["secret", "Allow", "allow_once", "Bash", "tc-"] {
        assert!(!raw.contains(leaked), "{leaked} in {raw}");
    }
}
