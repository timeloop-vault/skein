//! The phase service's two entry points for a structured harness's ACP
//! permission dialogs (#937): `structured_permission_opened` and
//! `structured_permission_closed`. The bookkeeping above them is
//! `structured::permissions_tests`; what ends a terminal permission is
//! `core.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;

use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::stream::HARNESS_PHASE_EVENT;
use crate::harness_phase::test_support::RecordingSink;
use crate::harness_phase::{ActivityPhase, ClientPhaseInput, PermissionOpen, PhaseService};

const T0: i64 = 1_000_000;
const ID: &str = "h";

struct Rig {
    svc: Arc<PhaseService>,
    sink: Arc<RecordingSink>,
    now: Arc<AtomicI64>,
}

impl Rig {
    /// `h` spawned and its Claude adapter attached.
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(T0));
        let c = Arc::clone(&now);
        let (svc, sink) =
            PhaseService::test_with_clock_and_sink(Arc::new(move || c.load(Ordering::SeqCst)));
        svc.spawned(ID, "room-1", false);
        svc.claude_attached(ID);
        Self { svc, sink, now }
    }

    fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    fn running(&self) {
        self.svc.claude_event(ID, &ClaudeEvent::AssistantTurn);
        assert_eq!(self.phase(), ActivityPhase::Running);
    }

    fn phase(&self) -> ActivityPhase {
        self.svc.get(ID).unwrap().phase
    }

    fn open(&self, tool: &str, agent: Option<&str>, when: PermissionOpen) -> bool {
        self.svc.structured_permission_opened(
            ID,
            Some(tool),
            agent.map(|_| "reviewer"),
            agent,
            when,
        )
    }

    /// Every `(from, to, source)` the stream reported for `h`, oldest first.
    fn transitions(&self) -> Vec<(String, String, String)> {
        self.svc.flush_outputs();
        self.sink
            .events()
            .into_iter()
            .inspect(|(e, _)| assert_eq!(e, HARNESS_PHASE_EVENT))
            .map(|(_, p)| serde_json::from_str::<Value>(&p).unwrap())
            .filter(|v| v["harnessId"] == ID)
            .flat_map(|v| v["transitions"].as_array().cloned().unwrap_or_default())
            .map(|t| {
                let s = |k: &str| t[k].as_str().unwrap().to_owned();
                (s("from"), s("to"), s("source"))
            })
            .collect()
    }

    fn last_transition(&self) -> (String, String, String) {
        self.transitions().pop().expect("a transition")
    }
}

#[test]
fn opened_from_running_moves_to_permission_with_the_dialogs_fields() {
    let r = Rig::new();
    r.running();
    r.advance(40);
    assert!(r.open("Bash", Some("B"), PermissionOpen::Always));

    let a = r.svc.get(ID).unwrap();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(a.permission_agent_type.as_deref(), Some("reviewer"));
    assert_eq!(a.permission_agent_id.as_deref(), Some("B"));
    assert_eq!(a.permission_at, Some(T0 + 40));
    assert_eq!(
        r.last_transition(),
        (
            "running".into(),
            "permission".into(),
            "acp-permission-request".into()
        )
    );
}

#[test]
fn opened_from_waiting_and_spawning_also_moves_to_permission() {
    let r = Rig::new();
    assert_eq!(r.phase(), ActivityPhase::Spawning);
    assert!(r.open("Bash", None, PermissionOpen::IfNotOpen));
    assert_eq!(r.phase(), ActivityPhase::Permission);

    let r = Rig::new();
    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase(), ActivityPhase::Waiting);
    assert!(r.open("Bash", None, PermissionOpen::Always));
    assert_eq!(r.phase(), ActivityPhase::Permission);
}

#[test]
fn if_not_open_while_already_in_permission_returns_false_and_changes_no_field() {
    let r = Rig::new();
    r.running();
    assert!(r.open("Bash", Some("B"), PermissionOpen::Always));
    let before = r.svc.get(ID).unwrap();
    let transitions = r.transitions().len();

    r.advance(500);
    assert!(!r.open("Edit", Some("C"), PermissionOpen::IfNotOpen));

    assert_eq!(r.svc.get(ID).unwrap(), before, "no field moved");
    assert_eq!(r.transitions().len(), transitions, "no transition either");
}

#[test]
fn always_while_already_in_permission_overwrites_the_tool_and_subagent() {
    let r = Rig::new();
    r.running();
    assert!(r.open("Bash", Some("B"), PermissionOpen::Always));
    r.advance(500);
    assert!(r.open("Edit", None, PermissionOpen::Always));

    let a = r.svc.get(ID).unwrap();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Edit"));
    assert_eq!(a.permission_agent_id, None);
    assert_eq!(a.permission_agent_type, None);
    assert_eq!(a.permission_at, Some(T0 + 500));
}

#[test]
fn opened_for_an_unknown_or_exited_harness_does_nothing() {
    let r = Rig::new();
    assert!(!r.svc.structured_permission_opened(
        "ghost",
        Some("Bash"),
        None,
        None,
        PermissionOpen::Always
    ));
    assert!(r.svc.get("ghost").is_none());

    r.svc.exited(ID, Some(0));
    assert!(!r.open("Bash", None, PermissionOpen::Always));
    assert_eq!(r.phase(), ActivityPhase::Exited);
}

#[test]
fn closed_leaves_permission_for_running_and_names_its_source() {
    let r = Rig::new();
    r.running();
    r.open("Bash", Some("B"), PermissionOpen::Always);
    r.svc.structured_permission_closed(ID);

    let a = r.svc.get(ID).unwrap();
    assert_eq!(a.phase, ActivityPhase::Running);
    assert_eq!(a.permission_tool, None);
    assert_eq!(a.permission_agent_id, None);
    assert_eq!(
        r.last_transition(),
        (
            "permission".into(),
            "running".into(),
            "acp-permission-resolved".into()
        )
    );
    assert!(
        r.transitions().iter().all(|t| t.1 != "waiting"),
        "never waiting"
    );
}

#[test]
fn closed_outside_permission_is_a_no_op() {
    for phase in ["spawning", "running", "waiting"] {
        let r = Rig::new();
        match phase {
            "running" => r.running(),
            "waiting" => r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt),
            _ => {}
        }
        let before = r.svc.get(ID).unwrap();
        let transitions = r.transitions();
        r.advance(100);
        r.svc.structured_permission_closed(ID);
        assert_eq!(r.svc.get(ID).unwrap(), before, "{phase}");
        assert_eq!(r.transitions(), transitions, "{phase}");
    }
    // Exited stays exited, and an unknown harness is not an error.
    let r = Rig::new();
    r.svc.exited(ID, Some(1));
    r.svc.structured_permission_closed(ID);
    assert_eq!(r.phase(), ActivityPhase::Exited);
    r.svc.structured_permission_closed("ghost");
}

/// Every transcript row or input that ends a terminal permission.
fn inferred_clears() -> Vec<ClaudeEvent> {
    vec![
        ClaudeEvent::SubagentToolResult {
            agent_id: "A".to_owned(),
        },
        ClaudeEvent::SubagentToolResult {
            agent_id: "B".to_owned(),
        },
        ClaudeEvent::ToolUseResult,
        ClaudeEvent::UserPrompt {
            task_notification: false,
        },
        ClaudeEvent::AwaitingPrompt,
        ClaudeEvent::SessionEnd,
    ]
}

#[test]
fn no_transcript_row_or_keystroke_ends_an_adapter_set_permission() {
    for agent in [None, Some("B")] {
        let r = Rig::new();
        r.running();
        assert!(r.open("AskUserQuestion", agent, PermissionOpen::Always));
        let before = r.svc.get(ID).unwrap();
        let transitions = r.transitions();

        for event in inferred_clears() {
            r.svc.claude_event(ID, &event);
            let a = r.svc.get(ID).unwrap();
            assert_eq!(a.phase, ActivityPhase::Permission, "{agent:?} {event:?}");
            assert_eq!(a.permission_tool, before.permission_tool, "{event:?}");
            assert_eq!(a.permission_agent_id, before.permission_agent_id);
            assert_eq!(a.permission_source, before.permission_source);
        }
        r.svc.client_input(
            ID,
            None,
            ClientPhaseInput::Input {
                data: "\r".to_owned(),
                empty_composer: false,
            },
        );
        assert_eq!(r.phase(), ActivityPhase::Permission, "keystroke");
        assert_eq!(r.transitions(), transitions);

        r.svc.structured_permission_closed(ID);
        // `inferred_clears` held an end of turn, which the release replays.
        assert_eq!(r.phase(), ActivityPhase::Waiting);
        assert_eq!(r.svc.get(ID).unwrap().permission_source, None);
    }
}

#[test]
fn an_exit_or_a_respawn_ends_an_adapter_set_permission() {
    let r = Rig::new();
    r.running();
    r.open("Bash", None, PermissionOpen::Always);
    r.svc.exited(ID, Some(1));
    assert_eq!(r.phase(), ActivityPhase::Exited);

    let r = Rig::new();
    r.running();
    r.open("Bash", None, PermissionOpen::Always);
    r.svc.spawned(ID, "room-1", false);
    assert_eq!(r.phase(), ActivityPhase::Spawning);
}

#[test]
fn a_hook_set_permission_is_still_cleared_by_the_transcript() {
    let r = Rig::new();
    r.running();
    r.svc.claude_permission_hook(ID, Some("Bash"), None, None);
    r.svc.claude_event(ID, &ClaudeEvent::ToolUseResult);
    assert_eq!(r.phase(), ActivityPhase::Running);
}

// ---- an end of turn that arrived while the dialog was open (#1169) ----

fn owned(from: &str, to: &str, source: &str) -> (String, String, String) {
    (from.into(), to.into(), source.into())
}

#[test]
fn an_end_of_turn_under_an_open_dialog_reads_waiting_on_release() {
    let r = Rig::new();
    r.running();
    r.advance(10);
    r.open("AskUserQuestion", None, PermissionOpen::Always);
    r.advance(10);
    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase(), ActivityPhase::Permission);
    // Shown again: `permission_at` moves past the end of turn, `phase_since` does not.
    r.advance(10);
    r.open("Bash", None, PermissionOpen::Always);
    let seen = r.transitions().len();

    r.svc.structured_permission_closed(ID);

    assert_eq!(r.phase(), ActivityPhase::Waiting);
    // Through `running`, so it notifies as any end of turn does.
    assert_eq!(
        r.transitions()[seen..],
        [
            owned("permission", "running", "acp-permission-resolved"),
            owned("running", "waiting", "l2c1-claude-end-turn"),
        ]
    );
}

#[test]
fn an_end_of_turn_after_the_release_goes_running_then_waiting() {
    let r = Rig::new();
    r.running();
    r.open("AskUserQuestion", None, PermissionOpen::Always);
    r.svc.structured_permission_closed(ID);
    assert_eq!(r.phase(), ActivityPhase::Running);

    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase(), ActivityPhase::Waiting);
    assert_eq!(
        r.last_transition(),
        owned("running", "waiting", "l2c1-claude-end-turn")
    );
}

#[test]
fn an_end_of_turn_with_work_outstanding_stays_running_on_release() {
    let r = Rig::new();
    r.running();
    r.svc.claude_event(
        ID,
        &ClaudeEvent::SubagentStart {
            agent_id: "a1".to_owned(),
            agent_type: None,
            description: None,
            initial: false,
        },
    );
    r.open("AskUserQuestion", None, PermissionOpen::Always);
    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    r.svc.structured_permission_closed(ID);

    assert_eq!(r.phase(), ActivityPhase::Running);
    assert!(r.svc.get(ID).unwrap().delegation_deferred_at.is_some());
    assert!(r.transitions().iter().all(|t| t.1 != "waiting"));
}

#[test]
fn an_end_of_turn_from_before_the_dialog_does_not_count() {
    let r = Rig::new();
    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase(), ActivityPhase::Waiting);
    r.advance(10);
    r.open("Bash", None, PermissionOpen::Always);
    r.svc.structured_permission_closed(ID);

    assert_eq!(r.phase(), ActivityPhase::Running);
}

#[test]
fn a_terminal_permission_still_ends_on_the_end_of_turn_itself() {
    let r = Rig::new();
    r.running();
    r.svc.claude_permission_hook(ID, Some("Bash"), None, None);
    r.svc.claude_event(ID, &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase(), ActivityPhase::Waiting);
    assert_eq!(
        r.last_transition(),
        owned("permission", "waiting", "l2c1-claude-end-turn")
    );

    let before = r.svc.get(ID).unwrap();
    r.svc.structured_permission_closed(ID);
    assert_eq!(r.svc.get(ID).unwrap(), before);
}
