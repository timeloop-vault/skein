//! Opening, concurrent dialogs, re-pointing the phase and releasing it.

use super::super::permissions::PermissionError;
use super::support::*;
use crate::acp::PermissionOutcome;
use crate::harness_phase::ActivityPhase;
use crate::harness_runner::StructuredPermissionSink;
use serde_json::{Value, json};

// ---- 1: the first request ------------------------------------------------

#[test]
fn the_first_request_opens_permission_once_with_the_tool_and_source() {
    let fx = Fx::new();
    fx.advance(25);
    fx.request(json!(1), "Bash", None);

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(a.permission_agent_id, None);
    assert_eq!(a.permission_agent_type, None);
    assert_eq!(a.permission_at, Some(T0 + 25));
    assert_eq!(fx.transitions_from("acp-permission-request"), 1);
    let dialog = &fx.perms.pending(H)[0];
    assert_eq!(dialog.opened_at_ms, T0 + 25);
    assert_eq!(dialog.title.as_deref(), Some("Run Bash"));
    assert_eq!(dialog.options.len(), 2);
}

// ---- 2: a second concurrent request -----------------------------------------

#[test]
fn a_second_concurrent_request_does_not_reopen_the_phase() {
    let fx = Fx::new();
    fx.subs.add("toolu_a", "A", "explore");
    fx.request(json!(1), "Bash", Some("toolu_a"));
    let before = fx.activity();

    fx.advance(300);
    fx.request(json!(2), "Edit", None);

    let after = fx.activity();
    assert_eq!(after, before, "no field of the phase moved");
    assert_eq!(after.permission_at, Some(T0));
    assert_eq!(after.permission_agent_id.as_deref(), Some("A"));
    assert_eq!(after.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(fx.transitions_from("acp-permission-request"), 1);
    assert_eq!(fx.pending_ids(), [json!(1), json!(2)], "oldest first");
}

#[test]
fn the_same_request_id_twice_is_one_dialog() {
    let fx = Fx::new();
    assert!(fx.perms.requested(H, permission(json!(1), "Bash", None)));
    let again = fx.perms.requested(H, permission(json!(1), "Bash", None));
    assert!(again, "still pending, so it must not be cancelled");
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.pending_counts(), [1], "no second event either");
}

// ---- 3: answering one of two --------------------------------------------------

#[test]
fn answering_the_shown_dialog_repoints_the_phase_at_the_remaining_one() {
    let fx = Fx::new();
    fx.subs.add("toolu_a", "A", "explore");
    fx.subs.add("toolu_b", "B", "reviewer");
    fx.request(json!(1), "Bash", Some("toolu_a"));
    fx.request(json!(2), "Edit", Some("toolu_b"));
    fx.advance(700);
    fx.allow(&json!(1)).unwrap();

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission, "still waiting on 2");
    assert_eq!(a.permission_tool.as_deref(), Some("Edit"));
    assert_eq!(a.permission_agent_id.as_deref(), Some("B"));
    assert_eq!(a.permission_agent_type.as_deref(), Some("reviewer"));
    assert_eq!(fx.pending_ids(), [json!(2)]);
    assert_eq!(fx.pending_counts(), [1, 2, 1]);
    // It never went through `running`.
    assert_eq!(fx.transitions_from("acp-permission-resolved"), 0);
}

#[test]
fn answering_a_dialog_the_phase_does_not_show_changes_no_phase() {
    let fx = Fx::new();
    fx.subs.add("toolu_a", "A", "explore");
    fx.request(json!(1), "Bash", Some("toolu_a"));
    fx.request(json!(2), "Edit", None);
    let before = fx.activity();
    let transitions = fx.transitions();

    fx.advance(700);
    fx.allow(&json!(2)).unwrap();

    assert_eq!(fx.activity(), before);
    assert_eq!(fx.transitions(), transitions);
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.pending_counts(), [1, 2, 1]);
}

// ---- 4: answering the last -------------------------------------------------------

#[test]
fn answering_the_last_dialog_releases_to_running_and_never_to_waiting() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);
    fx.allow(&json!(1)).unwrap();
    fx.allow(&json!(2)).unwrap();

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Running);
    assert_eq!(a.permission_tool, None);
    assert_eq!(a.permission_agent_id, None);
    let transitions = fx.transitions();
    assert_eq!(
        transitions.last().unwrap(),
        &(
            "permission".to_owned(),
            "running".to_owned(),
            "acp-permission-resolved".to_owned()
        )
    );
    assert!(
        transitions.iter().all(|t| t.1 != "waiting"),
        "never waiting: {transitions:?}"
    );
    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
    assert_eq!(
        *fx.backend.answers.lock(),
        [
            (json!(1), PermissionOutcome::Selected("allow".to_owned())),
            (json!(2), PermissionOutcome::Selected("allow".to_owned()))
        ]
    );
}

// ---- 5: withdrawn by the agent, session ended ---------------------------------------

#[test]
fn a_dialog_the_agent_withdraws_is_removed_and_releases_when_last() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);

    fx.perms.cancelled(H, &json!(2));
    assert_eq!(fx.phase(), ActivityPhase::Permission, "1 is still open");
    assert_eq!(fx.pending_ids(), [json!(1)]);

    fx.perms.cancelled(H, &json!(1));
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
    assert_eq!(fx.transitions_from("acp-permission-resolved"), 1);
    assert_eq!(fx.pending_counts(), [1, 2, 1, 0]);
    assert!(fx.backend.answers.lock().is_empty(), "nothing is sent back");
}

#[test]
fn withdrawing_the_shown_dialog_repoints_the_phase() {
    let fx = Fx::new();
    fx.subs.add("toolu_b", "B", "reviewer");
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", Some("toolu_b"));
    fx.perms.cancelled(H, &json!(1));
    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Edit"));
    assert_eq!(a.permission_agent_id.as_deref(), Some("B"));
}

#[test]
fn withdrawing_an_unknown_dialog_changes_nothing() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    let before = fx.activity();
    fx.perms.cancelled(H, &json!(99));
    fx.perms.cancelled("other", &json!(1));
    assert_eq!(fx.activity(), before);
    assert_eq!(fx.pending_ids(), [json!(1)]);
    assert_eq!(fx.pending_counts(), [1]);
}

#[test]
fn the_session_ending_drops_every_dialog_and_releases() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!("two"), "Edit", None);
    fx.perms.session_ended(H);

    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.transitions_from("acp-permission-resolved"), 1);
    assert_eq!(fx.pending_counts(), [1, 2, 0]);
    // The dialogs are gone for good: an answer finds nothing.
    assert_eq!(
        fx.allow(&json!(1)).unwrap_err(),
        PermissionError::UnknownRequest
    );
}

#[test]
fn the_session_ending_with_nothing_pending_is_silent() {
    let fx = Fx::new();
    let before = fx.activity();
    fx.perms.session_ended(H);
    assert_eq!(fx.activity(), before);
    assert_eq!(fx.client_events(), Vec::<Value>::new());
}
