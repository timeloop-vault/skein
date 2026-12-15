//! The `harness-started` event (#842): one per NEW process, saying resumed or
//! fresh and who asked.

use std::sync::Arc;

use serde_json::Value;
use skein_proto::harness_started::{HARNESS_STARTED_EVENT, StartInitiator};

use super::{Fx, Recording, harness, in_shell, room, shell_cmd};
use crate::harness_runner::EnsureRequest;

const SID: &str = "11111111-2222-3333-4444-555555555555";

/// Every `harness-started` payload so far, oldest first.
fn started(fx: &Fx) -> Vec<Value> {
    fx.events
        .0
        .lock()
        .iter()
        .filter(|(name, _)| name == HARNESS_STARTED_EVENT)
        .map(|(_, json)| serde_json::from_str(json).unwrap())
        .collect()
}

/// A record of `kind` with a stored session, played by a stand-in shell; the
/// probe answers `exists` (or fails when `None`).
fn fixture(kind: &str, session: Option<&str>, probe: Option<bool>) -> Fx {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(move |_| {
        probe.ok_or_else(|| "probe failed".to_owned())
    }));
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness("h1", kind, Some(vec![kind.to_owned()]), session)],
    ));
    fx
}

fn request(initiator: StartInitiator, rows: u16, cols: u16) -> EnsureRequest {
    EnsureRequest {
        room_id: "r1".to_owned(),
        harness_id: "h1".to_owned(),
        rows,
        cols,
        env_profile: None,
        restart: false,
        expect_cmd: None,
        expect_launch: None,
        run_shell: None,
        initiator,
    }
}

#[test]
fn a_reconcile_start_of_an_existing_session_is_resumed() {
    let fx = fixture("claude", Some(SID), Some(true));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    let e = &events[0];
    assert_eq!(e["roomId"], "r1");
    assert_eq!(e["harnessId"], "h1");
    assert_eq!(e["start"], "resumed");
    assert_eq!(e["initiator"], "reconcile");
    assert_eq!(e["sessionId"], SID);
    assert_eq!(e["sessionDropped"], false);
    assert!(e["seq"].as_u64().is_some(), "the seq envelope: {e}");
}

#[test]
fn a_reconcile_start_with_no_session_is_fresh() {
    let fx = fixture("claude", None, Some(true));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["start"], "fresh");
    assert_eq!(events[0]["initiator"], "reconcile");
    assert_eq!(events[0]["sessionDropped"], false);
    assert!(events[0]["sessionId"].is_string(), "a minted id");
}

#[test]
fn a_missing_session_starts_fresh_and_is_reported_dropped() {
    let fx = fixture("opencode", Some("ses_gone"), Some(false));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["start"], "fresh");
    assert_eq!(events[0]["sessionDropped"], true);
    assert_eq!(events[0]["sessionId"], Value::Null);
}

#[test]
fn an_unknown_probe_starts_fresh_and_keeps_the_stored_id() {
    let fx = fixture("opencode", Some("ses_kept"), None);
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["start"], "fresh");
    assert_eq!(events[0]["sessionDropped"], false);
    assert_eq!(events[0]["sessionId"], "ses_kept");
}

#[test]
fn a_view_ensure_reports_the_view_and_an_attach_reports_nothing() {
    let fx = fixture("claude", Some(SID), Some(true));
    let view = Recording::default();
    let sink = || {
        Some(Box::new(view.clone())
            as Box<
                dyn crate::stream_sink::StreamSink<crate::pty::PtyEvent>,
            >)
    };
    let out = fx
        .runner()
        .ensure_running(&request(StartInitiator::View, 24, 80), sink())
        .expect("ensure");
    assert!(out.started);
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["initiator"], "view");
    assert_eq!(events[0]["start"], "resumed");

    // The process is running: this only attaches.
    let out = fx
        .runner()
        .ensure_running(&request(StartInitiator::View, 30, 100), sink())
        .expect("attach");
    assert!(!out.started);
    assert_eq!(started(&fx).len(), 1, "an attach starts nothing");
}

#[test]
fn a_refused_spawn_emits_nothing() {
    let fx = fixture("claude", Some(SID), Some(true));
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| h.cmd = None)
        .unwrap();
    let err = fx
        .runner()
        .ensure_running(&request(StartInitiator::View, 24, 80), None)
        .err()
        .expect("refused");
    assert_eq!(err.code(), "no_cmd");
    let events = started(&fx);
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn a_shell_launch_is_reported_as_a_shell() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.create(room(
        "r1",
        &fx.work,
        vec![in_shell(harness(
            "h1",
            "claude",
            Some(shell_cmd()),
            Some(SID),
        ))],
    ));
    fx.runner()
        .ensure_running(&request(StartInitiator::View, 24, 80), None)
        .expect("ensure");
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["start"], "shell");
}
