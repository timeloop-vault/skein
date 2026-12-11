//! Answer errors and request ids.

use super::super::permissions::PermissionError;
use super::support::*;
use crate::acp::PermissionOutcome;
use crate::harness_phase::ActivityPhase;
use crate::harness_runner::StructuredPermissionSink;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

// ---- 6: answer errors ------------------------------------------------------------------

#[test]
fn an_unknown_request_or_harness_is_unknown_request() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    let err = fx.allow(&json!(99)).unwrap_err();
    assert_eq!(err, PermissionError::UnknownRequest);
    assert_eq!(err.code(), "unknown_request");
    assert!(err.to_string().starts_with("unknown_request: "));
    assert_eq!(
        fx.perms
            .answer("ghost", &json!(1), &PermissionOutcome::Cancelled)
            .unwrap_err(),
        PermissionError::UnknownRequest
    );
    assert!(fx.backend.answers.lock().is_empty());
    assert_eq!(fx.pending_ids(), [json!(1)]);
}

#[test]
fn an_option_that_was_not_offered_is_invalid_and_the_dialog_is_kept() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    let err = fx
        .perms
        .answer(
            H,
            &json!(1),
            &PermissionOutcome::Selected("always".to_owned()),
        )
        .unwrap_err();
    assert_eq!(err, PermissionError::InvalidOption);
    assert_eq!(err.code(), "invalid_option");
    assert!(fx.backend.answers.lock().is_empty(), "nothing was sent");
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    // A valid answer still works afterwards.
    fx.allow(&json!(1)).unwrap();
}

#[test]
fn a_session_that_is_gone_is_not_running_and_the_dialog_is_kept() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.backend.live.store(false, Ordering::SeqCst);
    *fx.backend.fail.lock() = Some("no session".to_owned());

    let err = fx.allow(&json!(1)).unwrap_err();
    assert_eq!(err, PermissionError::NotRunning);
    assert_eq!(err.code(), "not_running");
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    assert_eq!(fx.pending_counts(), [1], "no event for a failed answer");
}

#[test]
fn a_failed_send_on_a_live_session_is_send_failed_and_the_dialog_is_kept() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    *fx.backend.fail.lock() = Some("pipe closed".to_owned());

    let err = fx.allow(&json!(1)).unwrap_err();
    assert_eq!(err, PermissionError::SendFailed("pipe closed".to_owned()));
    assert_eq!(err.code(), "send_failed");
    assert_eq!(err.to_string(), "send_failed: pipe closed");
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);

    // And once the pipe works the same dialog can still be answered.
    *fx.backend.fail.lock() = None;
    fx.allow(&json!(1)).unwrap();
    assert_eq!(fx.phase(), ActivityPhase::Running);
}

#[test]
fn a_cancelled_outcome_is_accepted_for_any_known_dialog() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    // A dialog that offered no options at all can only be dismissed.
    let mut bare = permission(json!(2), "Edit", None);
    bare.options.clear();
    fx.perms.requested(H, bare);

    fx.perms
        .answer(H, &json!(1), &PermissionOutcome::Cancelled)
        .unwrap();
    fx.perms
        .answer(H, &json!(2), &PermissionOutcome::Cancelled)
        .unwrap();
    assert_eq!(
        *fx.backend.answers.lock(),
        [
            (json!(1), PermissionOutcome::Cancelled),
            (json!(2), PermissionOutcome::Cancelled)
        ]
    );
    assert_eq!(fx.phase(), ActivityPhase::Running);
}

// ---- 7: request ids -----------------------------------------------------------------------

#[test]
fn a_string_id_and_a_number_id_are_distinct_dialogs_echoed_unchanged() {
    let fx = Fx::new();
    fx.request(json!("7"), "Bash", None);
    fx.request(json!(7), "Edit", None);

    let pending = fx.perms.pending(H);
    assert_eq!(dialog_ids(&pending), [json!("7"), json!(7)]);
    assert!(pending[0].request_id.is_string());
    assert!(pending[1].request_id.is_number());

    fx.allow(&json!(7)).unwrap();
    assert_eq!(
        *fx.backend.answers.lock(),
        [(json!(7), PermissionOutcome::Selected("allow".to_owned()))]
    );
    assert_eq!(fx.pending_ids(), [json!("7")]);

    fx.allow(&json!("7")).unwrap();
    assert_eq!(fx.backend.answers.lock()[1].0, json!("7"));
    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
}
