//! A request for a session that is gone, and an answer that lost a race.

use super::super::permissions::PermissionError;
use super::support::*;
use crate::harness_phase::ActivityPhase;
use crate::harness_runner::StructuredPermissionSink;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

// ---- a request outliving its session ---------------------------------------------------

fn assert_dropped(fx: &Fx) {
    let before = fx.activity();
    let transitions = fx.transitions();
    let taken = fx.perms.requested(H, permission(json!(1), "Bash", None));
    assert!(!taken, "the caller must answer it");
    assert_eq!(fx.pending_ids(), Vec::<Value>::new(), "nothing stored");
    assert_eq!(fx.activity(), before, "no phase change");
    assert_eq!(fx.transitions(), transitions);
    assert_eq!(fx.client_events(), Vec::<Value>::new(), "no event");
    assert_ne!(fx.phase(), ActivityPhase::Permission);
}

#[test]
fn a_request_for_a_session_that_is_not_live_is_dropped() {
    let fx = Fx::new();
    fx.backend.live.store(false, Ordering::SeqCst);
    assert_dropped(&fx);
}

#[test]
fn a_request_for_a_harness_with_no_session_is_dropped() {
    let fx = Fx::new();
    *fx.backend.session.lock() = None;
    assert_dropped(&fx);
}

#[test]
fn a_request_for_a_live_session_is_still_stored_and_opens_the_phase() {
    let fx = Fx::new();
    assert!(fx.perms.requested(H, permission(json!(1), "Bash", None)));
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    // The same fake going away afterwards drops the next one only.
    fx.backend.live.store(false, Ordering::SeqCst);
    fx.request(json!(2), "Edit", None);
    assert_eq!(fx.pending_ids(), [json!(1)]);
}

// ---- an answer that lost the race ------------------------------------------------------

#[test]
fn a_lost_race_on_the_last_dialog_is_unknown_request_and_releases_the_phase() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.backend.not_pending.store(true, Ordering::SeqCst);

    let err = fx.allow(&json!(1)).unwrap_err();
    assert_eq!(err, PermissionError::UnknownRequest);
    assert_eq!(err.code(), "unknown_request");
    assert_eq!(fx.pending_ids(), Vec::<Value>::new(), "the dialog is gone");
    assert_eq!(fx.phase(), ActivityPhase::Running, "released, not waiting");
    assert_eq!(fx.transitions_from("acp-permission-resolved"), 1);
    assert_eq!(fx.pending_counts(), [1, 0]);
    assert!(fx.backend.answers.lock().is_empty());
    // A second answer finds nothing, like any answered dialog.
    assert_eq!(
        fx.allow(&json!(1)).unwrap_err(),
        PermissionError::UnknownRequest
    );
}

#[test]
fn a_lost_race_on_the_shown_dialog_repoints_the_phase_at_the_other() {
    let fx = Fx::new();
    fx.subs.add("toolu_b", "B", "reviewer");
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", Some("toolu_b"));
    fx.backend.not_pending.store(true, Ordering::SeqCst);

    assert_eq!(
        fx.allow(&json!(1)).unwrap_err(),
        PermissionError::UnknownRequest
    );
    assert_eq!(fx.pending_ids(), [json!(2)]);
    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission, "2 is still open");
    assert_eq!(a.permission_tool.as_deref(), Some("Edit"));
    assert_eq!(a.permission_agent_id.as_deref(), Some("B"));
    assert_eq!(fx.pending_counts(), [1, 2, 1]);
}

#[test]
fn a_lost_race_on_a_dialog_the_phase_does_not_show_changes_no_phase() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);
    let before = fx.activity();
    fx.backend.not_pending.store(true, Ordering::SeqCst);

    assert_eq!(
        fx.allow(&json!(2)).unwrap_err(),
        PermissionError::UnknownRequest
    );
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.activity(), before);
}

#[test]
fn a_write_failure_is_not_a_lost_race_and_keeps_the_dialog() {
    // The contrast: `Failed` on a live session keeps the dialog (see
    // `a_failed_send_on_a_live_session_is_send_failed_and_the_dialog_is_kept`);
    // only `NotPending` removes it.
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    *fx.backend.fail.lock() = Some("pipe closed".to_owned());
    fx.backend.not_pending.store(true, Ordering::SeqCst);
    assert_eq!(
        fx.allow(&json!(1)).unwrap_err(),
        PermissionError::SendFailed("pipe closed".to_owned())
    );
    assert_eq!(fx.pending_ids(), [json!(1)]);
}

#[test]
fn a_lost_race_while_the_session_has_gone_is_not_running() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.backend.not_pending.store(true, Ordering::SeqCst);
    fx.backend.live.store(false, Ordering::SeqCst);
    assert_eq!(
        fx.allow(&json!(1)).unwrap_err(),
        PermissionError::NotRunning
    );
    assert_eq!(fx.pending_ids(), [json!(1)]);
}
