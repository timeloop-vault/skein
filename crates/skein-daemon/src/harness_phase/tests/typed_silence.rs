//! #1080: a typed Enter that writes no transcript must not degrade the
//! harness. The machine rule, then the service wiring with an injected probe.

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::harness_phase::client_input::ClientPhaseInput;
use crate::harness_phase::constants::ADAPTER_SILENT_AFTER_MS;
use crate::harness_phase::service::PhaseService;
use crate::harness_phase::test_support::Rig;
use crate::harness_phase::{DegradedBy, SupervisorFacts, TransitionSource};
use crate::prompt_delivery::{GateFacts, PhaseFacts, can_insert};
use skein_proto::harness_kind::HarnessKind;

const ID: &str = "w_1";

/// Spawned, adapter attached, launch reported.
fn launched() -> Rig {
    let mut rig = Rig::new();
    rig.spawned(ID);
    rig.m.attach_authoritative_source(ID);
    launch(&mut rig);
    rig
}

fn launch(rig: &mut Rig) {
    rig.m
        .note_launch_signal(ID, TransitionSource::L2c1ClaudeSessionStart, rig.now);
}

/// What the service does at the expiry instant, with a probe saying `exists`:
/// stand down, then tick.
fn expire(rig: &mut Rig, exists: Option<bool>) {
    rig.now += ADAPTER_SILENT_AFTER_MS;
    for (id, armed_at) in rig.m.typed_silence_due(rig.now) {
        if exists == Some(false) {
            rig.m.stand_down_unanswered_enter(&id, armed_at);
        }
    }
    rig.m.tick(rig.now);
}

fn assert_degraded(rig: &Rig) {
    let a = rig.m.get(ID).unwrap();
    assert!(!a.authoritative);
    assert_eq!(a.degraded_by, Some(DegradedBy::AdapterSilent));
}

#[test]
fn an_enter_with_no_transcript_leaves_the_harness_healthy_and_rearms() {
    let mut rig = launched();
    rig.m.record_input(ID, "\r", false, rig.now);
    expire(&mut rig, Some(false));

    let a = rig.m.get(ID).unwrap();
    assert!(a.authoritative);
    assert!(!a.adapter_silent);
    assert_eq!(a.prompt_submitted_at, None);
    let gate = GateFacts {
        kind: HarnessKind::Claude,
        pty_live: true,
        structured: false,
        structured_live: false,
        runs_its_tool: true,
        phase: Some(PhaseFacts {
            injected: true,
            ..PhaseFacts::from(a)
        }),
        last_output_at: None,
        bracketed_paste: true,
        now_ms: rig.now,
    };
    assert_eq!(can_insert(&gate), Ok(()));
    assert_eq!(rig.m.next_deadline(rig.now), None);

    rig.m.record_input(ID, "\r", false, rig.now);
    assert_eq!(rig.m.get(ID).unwrap().prompt_submitted_at, Some(rig.now));
}

#[test]
fn an_unheard_transcript_that_exists_still_degrades() {
    let mut rig = launched();
    rig.m.record_input(ID, "\r", false, rig.now);
    expire(&mut rig, Some(true));
    assert_degraded(&rig);
}

#[test]
fn a_probe_that_cannot_tell_still_degrades() {
    let mut rig = launched();
    rig.m.record_input(ID, "\r", false, rig.now);
    expire(&mut rig, None);
    assert_degraded(&rig);
}

#[test]
fn a_seam_submit_is_never_stood_down() {
    let mut rig = launched();
    rig.m.note_prompt_submitted(ID, rig.now);
    expire(&mut rig, Some(false));
    assert_degraded(&rig);
}

#[test]
fn a_seam_submit_takes_over_a_typed_enters_arm() {
    let mut rig = launched();
    rig.m.record_input(ID, "\r", false, rig.now);
    rig.now += 9_000;
    rig.m.note_prompt_submitted(ID, rig.now);
    assert_eq!(rig.m.get(ID).unwrap().prompt_submitted_at, Some(rig.now));
    expire(&mut rig, Some(false));
    assert_degraded(&rig);
}

#[test]
fn without_a_launch_signal_it_still_degrades() {
    let mut rig = Rig::new();
    rig.spawned(ID);
    rig.m.attach_authoritative_source(ID);
    // Past `spawning` with no launch signal (synthetic, as in #404's test).
    rig.m.store.get_mut(ID).unwrap().phase = crate::harness_phase::ActivityPhase::Waiting;
    rig.m.record_input(ID, "\r", false, rig.now);
    expire(&mut rig, Some(false));
    assert_degraded(&rig);
}

#[test]
fn the_adapter_speaking_before_the_stand_down_makes_it_a_no_op() {
    let mut rig = launched();
    rig.m.record_input(ID, "\r", false, rig.now);
    let armed = rig.now;
    rig.now += ADAPTER_SILENT_AFTER_MS;
    let due = rig.m.typed_silence_due(rig.now);
    assert_eq!(due, vec![(ID.to_owned(), armed)]);

    rig.m.adapter_delivered(ID, true, rig.now);
    rig.m.stand_down_unanswered_enter(ID, armed);
    assert_eq!(rig.m.get(ID).unwrap().prompt_submitted_at, Some(armed));
}

#[test]
fn the_service_probes_with_the_lock_released_and_stands_down() {
    let now = Arc::new(AtomicI64::new(1_000_000));
    let c = Arc::clone(&now);
    let svc = PhaseService::test_with_clock(Arc::new(move || c.load(Ordering::SeqCst)));
    let calls = Arc::new(AtomicUsize::new(0));
    let weak = Arc::new(OnceLock::new());
    weak.set(Arc::downgrade(&svc)).unwrap();
    let seen = Arc::clone(&calls);
    svc.set_transcript_probe(Arc::new(move |id| {
        // Would deadlock if the service lock were held here.
        let svc: Arc<PhaseService> = weak.get().unwrap().upgrade().unwrap();
        assert!(svc.get(id).is_some());
        seen.fetch_add(1, Ordering::SeqCst);
        Some(false)
    }));
    svc.spawned(ID, "room-1", true);
    svc.claude_attached(ID);
    svc.client_input(ID, None, ClientPhaseInput::LaunchSignal);
    svc.client_input(
        ID,
        None,
        ClientPhaseInput::Input {
            data: "\r".to_owned(),
            empty_composer: false,
        },
    );

    svc.tick_once(&SupervisorFacts::default());
    assert_eq!(calls.load(Ordering::SeqCst), 0, "not due yet");
    now.fetch_add(ADAPTER_SILENT_AFTER_MS, Ordering::SeqCst);
    svc.tick_once(&SupervisorFacts::default());

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let a = svc.get(ID).unwrap();
    assert!(a.authoritative);
    assert!(!a.adapter_silent);
    assert_eq!(a.prompt_submitted_at, None);
}

/// A launched, typed-Enter harness already past its expiry, then the real
/// deadline driver over it. Returns once the driver has ticked and slept.
fn drive_expired(exists: bool) -> Arc<PhaseService> {
    let now = Arc::new(AtomicI64::new(1_000_000));
    let c = Arc::clone(&now);
    let svc = PhaseService::test_with_clock(Arc::new(move || c.load(Ordering::SeqCst)));
    svc.set_transcript_probe(Arc::new(move |_| Some(exists)));
    svc.spawned(ID, "room-1", true);
    svc.claude_attached(ID);
    svc.client_input(ID, None, ClientPhaseInput::LaunchSignal);
    svc.client_input(
        ID,
        None,
        ClientPhaseInput::Input {
            data: "\r".to_owned(),
            empty_composer: false,
        },
    );
    now.fetch_add(ADAPTER_SILENT_AFTER_MS, Ordering::SeqCst);
    drop(svc.start_deadline_driver().expect("thread"));
    let started = Instant::now();
    while svc.driver_ticks.load(Ordering::Relaxed) == 0 || !svc.driver_is_asleep() {
        assert!(started.elapsed() < Duration::from_secs(10), "no tick");
        std::thread::sleep(Duration::from_millis(5));
    }
    svc
}

#[test]
fn the_deadline_driver_stands_down_before_it_ticks() {
    let a = drive_expired(false).get(ID).unwrap();
    assert!(a.authoritative);
    assert!(!a.adapter_silent);
    assert_eq!(a.prompt_submitted_at, None);
}

#[test]
fn the_deadline_driver_degrades_when_a_transcript_exists() {
    let a = drive_expired(true).get(ID).unwrap();
    assert!(!a.authoritative);
    assert_eq!(a.degraded_by, Some(DegradedBy::AdapterSilent));
}
