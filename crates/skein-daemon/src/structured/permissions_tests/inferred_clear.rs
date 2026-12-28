//! Transcript rows that would end a terminal permission, while an ACP dialog
//! is pending.

use super::support::*;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::ActivityPhase;
use serde_json::{Value, json};

// ---- 9: an inferred clear while a dialog is pending ----------------------------------------------

#[test]
fn a_tool_result_leaves_the_phase_and_the_dialog() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);

    assert_eq!(fx.phase(), ActivityPhase::Permission);
    assert_eq!(fx.pending_ids(), [json!(1)], "the dialog is still pending");
    assert_eq!(fx.pending_counts(), [1], "and no event announced a change");
}

#[test]
fn a_user_prompt_leaves_the_phase_the_same_way() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(
        H,
        &ClaudeEvent::UserPrompt {
            task_notification: false,
        },
    );
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    assert_eq!(fx.pending_ids(), [json!(1)]);
}

#[test]
fn a_further_request_after_a_tool_result_keeps_the_oldest_dialogs_marking() {
    let fx = Fx::new();
    fx.subs.add("toolu_a", "A", "explore");
    fx.request(json!(1), "Bash", Some("toolu_a"));
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);

    fx.advance(900);
    fx.request(json!(2), "Edit", None);

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"), "the oldest's");
    assert_eq!(a.permission_agent_id.as_deref(), Some("A"));
    assert_eq!(a.permission_at, Some(T0), "not opened again");
    assert_eq!(fx.transitions_from("acp-permission-request"), 1);
    assert_eq!(fx.pending_ids(), [json!(1), json!(2)]);
}

#[test]
fn answering_the_last_dialog_after_a_tool_result_releases_once() {
    let fx = Fx::new();
    fx.request(json!(1), "Bash", None);
    fx.phase.claude_event(H, &ClaudeEvent::ToolUseResult);
    fx.allow(&json!(1)).unwrap();

    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.pending_ids(), Vec::<Value>::new());
    assert_eq!(fx.transitions_from("acp-permission-resolved"), 1);
}
