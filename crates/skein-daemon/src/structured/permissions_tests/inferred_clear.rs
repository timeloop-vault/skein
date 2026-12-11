//! An inferred clear while a dialog is pending.

use super::support::*;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::ActivityPhase;
use serde_json::{Value, json};

// ---- 9: an inferred clear while a dialog is pending ----------------------------------------------

#[test]
fn an_inferred_clear_moves_the_phase_but_not_the_dialog() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);

    assert_eq!(
        fx.phase(),
        ActivityPhase::Running,
        "the transcript cleared it"
    );
    assert_eq!(fx.pending_ids(), [json!(1)], "the dialog is still pending");
    assert_eq!(fx.pending_counts(), [1], "and no event announced a change");
}

#[test]
fn a_user_prompt_clears_the_phase_the_same_way() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(
        H,
        &ClaudeEvent::UserPrompt {
            task_notification: false,
        },
    );
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.pending_ids(), [json!(1)]);
}

#[test]
fn a_further_request_after_an_inferred_clear_reopens_with_the_oldest_dialog() {
    let fx = Fx::new();
    fx.subs.add("toolu_a", "A", "explore");
    fx.request(json!(1), "Bash", Some("toolu_a"));
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);
    assert_eq!(fx.phase(), ActivityPhase::Running);

    fx.advance(900);
    fx.request(json!(2), "Edit", None);

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission, "IfNotOpen re-opened");
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"), "the oldest's");
    assert_eq!(a.permission_agent_id.as_deref(), Some("A"));
    assert_eq!(a.permission_at, Some(T0 + 900));
    assert_eq!(fx.transitions_from("acp-permission-request"), 2);
    assert_eq!(fx.pending_ids(), [json!(1), json!(2)]);
}

#[test]
fn answering_the_last_dialog_after_an_inferred_clear_changes_no_phase() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);
    fx.allow(&json!(1)).unwrap();

    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
    assert_eq!(
        fx.transitions_from("acp-permission-resolved"),
        0,
        "there was no permission left to release"
    );
}

#[test]
fn answering_the_shown_dialog_after_an_inferred_clear_reasserts_permission() {
    // Pins the current behaviour: `shown` is not reset by an inferred clear,
    // so answering it re-opens the phase for the dialog that remains.
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);
    assert_eq!(fx.phase(), ActivityPhase::Running);

    fx.allow(&json!(1)).unwrap();
    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Edit"));
}
