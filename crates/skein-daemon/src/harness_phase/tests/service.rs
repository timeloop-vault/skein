//! `PhaseService` (#732): the driver around the pure machine, on a fake
//! clock.

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::agent_api::hermes_event::HarnessHermesHook;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_events_opencode::OpencodeEvent;
use crate::harness_phase::client_input::ClientPhaseInput;
use crate::harness_phase::constants::{ADAPTER_SILENT_AFTER_MS, IDLE_AFTER_MS, TICK_INTERVAL_MS};
use crate::harness_phase::service::PhaseService;
use crate::harness_phase::sinks::{ClaudePhaseSink, Tee};
use crate::harness_phase::types::ActivityPhase;
use crate::harness_phase::{ScreenReading, SessionSwitch, SupervisorFacts};
use crate::harness_work_hermes::HermesWorkEvent;
use crate::prompt_delivery::facts::{GateFacts, PhaseFacts};
use crate::prompt_delivery::gate::{LAUNCH_READY_CAP_MS, RefusalCode, can_send};
use crate::stream_sink::StreamSink;
use skein_proto::harness_kind::HarnessKind;

const T0: i64 = 1_000_000;

struct Rig {
    svc: Arc<PhaseService>,
    now: Arc<AtomicI64>,
}

impl Rig {
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(T0));
        let c = Arc::clone(&now);
        let svc = PhaseService::test_with_clock(Arc::new(move || c.load(Ordering::SeqCst)));
        Self { svc, now }
    }

    fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    /// Advance in whole tick intervals, ticking at each, like the thread does.
    fn run(&self, ms: i64) {
        let mut left = ms;
        while left > 0 {
            let step = left.min(TICK_INTERVAL_MS);
            self.advance(step);
            self.svc.tick_once(&SupervisorFacts::default());
            left -= step;
        }
    }

    fn spawn(&self, id: &str) {
        self.svc.spawned(id, "room-1", false);
    }

    fn spawn_injected(&self, id: &str) {
        self.svc.spawned(id, "room-1", true);
    }

    fn phase(&self, id: &str) -> ActivityPhase {
        self.svc.get(id).unwrap().phase
    }

    fn input(&self, id: &str, i: ClientPhaseInput) {
        self.svc.client_input(id, None, i);
    }
}

#[test]
fn spawned_output_then_tick_to_idle_produces_rust_transitions() {
    let r = Rig::new();
    r.spawn("h");
    assert_eq!(r.phase("h"), ActivityPhase::Spawning);
    r.svc.record_output("h", "hello");
    assert_eq!(r.phase("h"), ActivityPhase::Running);
    r.run(IDLE_AFTER_MS + TICK_INTERVAL_MS);
    assert_eq!(r.phase("h"), ActivityPhase::Idle);
}

#[test]
fn claude_events_reach_the_machine_through_the_translator() {
    let r = Rig::new();
    r.spawn("h");
    // Before an attach the translator is not live: events are dropped.
    r.svc.claude_event(
        "h",
        &ClaudeEvent::UserPrompt {
            task_notification: false,
        },
    );
    assert_eq!(r.phase("h"), ActivityPhase::Spawning);
    r.svc.claude_attached("h");
    assert!(r.svc.get("h").unwrap().authoritative);
    r.svc.claude_event(
        "h",
        &ClaudeEvent::UserPrompt {
            task_notification: false,
        },
    );
    assert_eq!(r.phase("h"), ActivityPhase::Running);
    r.advance(500);
    r.svc.claude_event("h", &ClaudeEvent::AwaitingPrompt);
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
    r.svc.claude_detached("h");
    assert!(!r.svc.get("h").unwrap().authoritative);
}

#[test]
fn opencode_events_reach_the_machine() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.opencode_attached("h", false);
    r.svc.opencode_event("h", &OpencodeEvent::SessionBusy);
    assert_eq!(r.phase("h"), ActivityPhase::Running);
    r.svc.opencode_event("h", &OpencodeEvent::SessionIdle);
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
    r.svc.opencode_detached("h");
    assert!(!r.svc.get("h").unwrap().authoritative);
}

/// The gate's answer after an opencode attach and its connect events, with
/// the terminal drawing right now.
fn opencode_first_send(r: &Rig, sidecar: bool) -> Result<(), RefusalCode> {
    r.svc.opencode_attached("h", sidecar);
    r.svc.opencode_event("h", &OpencodeEvent::Connected);
    r.svc
        .opencode_event("h", &OpencodeEvent::SessionBaselineIdle);
    let now = r.now.load(Ordering::SeqCst);
    let facts = GateFacts {
        kind: HarnessKind::Opencode,
        pty_live: true,
        structured: false,
        structured_live: false,
        runs_its_tool: true,
        phase: r.svc.get("h").as_ref().map(PhaseFacts::from),
        last_output_at: Some(now),
        bracketed_paste: true,
        now_ms: now,
    };
    can_send(&facts, "x").map_err(|r| r.code)
}

#[test]
fn a_sidecar_attach_holds_the_first_send_and_a_respawn_resets_it() {
    let r = Rig::new();
    r.spawn_injected("h");
    assert_eq!(opencode_first_send(&r, true), Err(RefusalCode::Settling));
    r.advance(LAUNCH_READY_CAP_MS);
    assert_eq!(opencode_first_send(&r, true), Ok(()));
    r.spawn_injected("h");
    assert_eq!(opencode_first_send(&r, true), Err(RefusalCode::Settling));
    // A respawn drops the flag too: a v1 process is not held.
    r.spawn_injected("h");
    assert_eq!(opencode_first_send(&r, false), Ok(()));
}

#[test]
fn a_tui_hosted_attach_does_not_hold_the_first_send() {
    let r = Rig::new();
    r.spawn_injected("h");
    assert_eq!(opencode_first_send(&r, false), Ok(()));
}

#[test]
fn hermes_hook_and_work_reach_the_machine() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.hermes_attached("h", None);
    let hook = HarnessHermesHook {
        room_id: "room-1".into(),
        harness_id: "h".into(),
        event: "pre_llm_call".into(),
        ..HarnessHermesHook::default()
    };
    let out = r.svc.hermes_hook("h", &hook);
    assert!(!out.turn_ended);
    assert_eq!(r.phase("h"), ActivityPhase::Running);
    r.svc.hermes_work(
        "h",
        &HermesWorkEvent::SubagentStart {
            agent_id: "a1".into(),
            description: None,
            initial: false,
        },
    );
    assert_eq!(r.svc.work_snapshot(["h"])["h"].subagents, 1);
    r.svc.hermes_detached("h");
    assert_eq!(r.svc.work_snapshot(["h"])["h"].subagents, 0);
}

#[test]
fn claude_permission_hook_enters_permission() {
    let r = Rig::new();
    r.spawn("h");
    r.svc
        .claude_permission_hook("h", Some("Bash"), Some("reviewer"), Some("ag1"));
    let a = r.svc.get("h").unwrap();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(a.permission_agent_id.as_deref(), Some("ag1"));
}

#[test]
fn client_input_input_records_user_input() {
    let r = Rig::new();
    r.spawn("h");
    r.input(
        "h",
        ClientPhaseInput::Input {
            data: "a".into(),
            empty_composer: false,
        },
    );
    assert!(r.svc.get("h").unwrap().has_user_input);
}

#[test]
fn client_input_prompt_submitted_stamps_the_submit() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.prompt_submitted("h");
    assert_eq!(r.svc.get("h").unwrap().last_submit_at, Some(T0));
}

#[test]
fn client_input_mute_induced_output_drops_the_next_output() {
    let r = Rig::new();
    r.spawn("h");
    r.input("h", ClientPhaseInput::MuteInducedOutput);
    r.svc.record_output("h", "redraw");
    assert_eq!(r.svc.get("h").unwrap().last_output_at, None);
    assert_eq!(r.phase("h"), ActivityPhase::Spawning);
}

#[test]
fn a_screen_reading_drives_the_screen_phase() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.record_output("h", "x");
    r.svc.set_screen_reading("h", Some(ScreenReading::Waiting));
    r.run(3 * TICK_INTERVAL_MS);
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
}

#[test]
fn the_stored_screen_reading_stands_in_for_the_hermes_launch_signal() {
    let r = Rig::new();
    r.spawn("h");
    // Without a binding the reading is ignored, so bind first.
    r.svc.hermes_attached("h", None);
    r.svc.set_screen_reading("h", Some(ScreenReading::Waiting));
    r.run(TICK_INTERVAL_MS);
    assert_eq!(r.phase("h"), ActivityPhase::Spawning);
    r.run(TICK_INTERVAL_MS);
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
    assert!(r.svc.get("h").unwrap().launch_signal_at.is_some());
}

#[test]
fn client_input_launch_signal_moves_spawning_to_waiting() {
    let r = Rig::new();
    r.spawn("h");
    r.input("h", ClientPhaseInput::LaunchSignal);
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
}

#[test]
fn client_input_session_switched_moves_running_to_waiting() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.record_output("h", "x");
    r.input(
        "h",
        ClientPhaseInput::SessionSwitched {
            switch: SessionSwitch::Clear,
        },
    );
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
}

#[test]
fn client_input_recover_unheard_silence_regrants_authority() {
    let r = Rig::new();
    r.spawn("h");
    r.input("h", ClientPhaseInput::LaunchSignal);
    r.svc.claude_attached("h");
    r.svc.prompt_submitted("h");
    r.run(ADAPTER_SILENT_AFTER_MS + TICK_INTERVAL_MS);
    let degraded = r.svc.get("h").unwrap();
    assert!(degraded.adapter_silent && !degraded.authoritative);
    r.svc.recover_unheard_silence("h");
    let a = r.svc.get("h").unwrap();
    assert!(a.authoritative && a.silence_recovered && !a.adapter_silent);
}

#[test]
fn respawn_replaces_the_record_and_the_old_adapter_state() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.claude_attached("h");
    r.svc.exited("h", Some(1));
    assert_eq!(r.phase("h"), ActivityPhase::Exited);
    r.svc.spawned("h", "room-1", true);
    let a = r.svc.get("h").unwrap();
    assert_eq!(
        (a.phase, a.injected, a.authoritative),
        (ActivityPhase::Spawning, true, false)
    );
    // The old translator is gone: its events are dropped until re-attached.
    r.svc.claude_event("h", &ClaudeEvent::AssistantTurn);
    assert_eq!(r.phase("h"), ActivityPhase::Spawning);
}

#[test]
fn forget_clears_everything() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.claude_attached("h");
    r.svc.opencode_attached("h", false);
    r.svc.hermes_attached("h", Some("s1".into()));
    r.svc.claude_event(
        "h",
        &ClaudeEvent::SubagentStart {
            agent_id: "a1".into(),
            agent_type: None,
            description: None,
            initial: false,
        },
    );
    assert_eq!(r.svc.work_snapshot(["h"])["h"].subagents, 1);
    r.svc.forget("h");
    assert!(r.svc.get("h").is_none());
    assert!(r.svc.phase_snapshot().is_empty());
    assert_eq!(r.svc.work_snapshot(["h"])["h"].subagents, 0);
    r.svc.with(|s, _| {
        assert!(s.claude.is_empty() && s.opencode.is_empty() && s.hermes.is_empty());
        assert!(s.meta.is_empty());
    });
}

#[test]
fn the_ticker_ticks_and_stops_when_the_service_is_dropped() {
    let r = Rig::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let handle = r
        .svc
        .start_ticker_every(
            Duration::from_millis(5),
            Arc::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
                SupervisorFacts::default()
            }),
        )
        .expect("thread");
    let deadline = Instant::now() + Duration::from_secs(5);
    while calls.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(calls.load(Ordering::SeqCst) >= 2);
    drop(r);
    handle
        .join()
        .expect("ticker exits once the service is gone");
}

// ---- sinks ------------------------------------------------------------

struct Recorder(Arc<Mutex<Vec<ClaudeEvent>>>);

impl StreamSink<ClaudeEvent> for Recorder {
    fn send(&self, item: ClaudeEvent) -> Result<(), String> {
        self.0.lock().unwrap().push(item);
        Ok(())
    }
}

struct Closed;

impl StreamSink<ClaudeEvent> for Closed {
    fn send(&self, _item: ClaudeEvent) -> Result<(), String> {
        Err("channel closed".into())
    }
}

fn phase_sink(r: &Rig) -> ClaudePhaseSink {
    ClaudePhaseSink {
        service: Arc::clone(&r.svc),
        harness_id: "h".into(),
    }
}

#[test]
fn tee_delivers_to_both_sinks() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.claude_attached("h");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let tee = Tee::new(Recorder(Arc::clone(&seen)), phase_sink(&r));
    assert!(tee.send(ClaudeEvent::AssistantTurn).is_ok());
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(r.phase("h"), ActivityPhase::Running);
}

#[test]
fn tee_reports_the_client_result_and_survives_a_failing_client_sink() {
    let r = Rig::new();
    r.spawn("h");
    r.svc.claude_attached("h");
    let tee = Tee::new(Closed, phase_sink(&r));
    assert_eq!(
        tee.send(ClaudeEvent::AssistantTurn),
        Err("channel closed".to_owned())
    );
    // The phase sink still heard it.
    assert_eq!(r.phase("h"), ActivityPhase::Running);
    assert!(tee.send(ClaudeEvent::AwaitingPrompt).is_err());
    assert_eq!(r.phase("h"), ActivityPhase::Waiting);
}
