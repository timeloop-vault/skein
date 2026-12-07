//! The Hermes launch stand-in (`launch_watch.rs`): the daemon's stored screen
//! reading, sampled on the tick, stands in for a launch hook.

use crate::harness_phase::constants::TICK_INTERVAL_MS;
use crate::harness_phase::{ActivityPhase, PhaseMachine, ScreenReading, TransitionSource};

const H: &str = "h";
const W: Option<ScreenReading> = Some(ScreenReading::Waiting);
const R: Option<ScreenReading> = Some(ScreenReading::Running);

/// A spawned harness at t=0 with a watch registered (the Hermes binding).
fn watched() -> PhaseMachine {
    let mut m = PhaseMachine::new();
    m.spawned(H, 0);
    m.watch_launch_screen(H);
    m
}

fn phase(m: &PhaseMachine) -> ActivityPhase {
    m.get(H).unwrap().phase
}

/// Set `reading` (None withdraws), then tick at the next whole second.
fn step(m: &mut PhaseMachine, reading: Option<ScreenReading>, n: i64) {
    m.set_screen_reading(H, reading);
    m.tick(n * TICK_INTERVAL_MS);
}

#[test]
fn two_waiting_samples_fire_the_launch_signal() {
    let mut m = watched();
    step(&mut m, W, 1);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
    m.tick(2 * TICK_INTERVAL_MS);
    assert_eq!(phase(&m), ActivityPhase::Waiting);
    let t = m.drain_transitions().pop().unwrap();
    assert_eq!(t.source, TransitionSource::L2c3HermesReady);
    assert!(m.get(H).unwrap().launch_signal_at.is_some());
}

#[test]
fn sampling_is_paced_at_the_tick_interval() {
    let mut m = watched();
    step(&mut m, W, 1);
    // A second tick inside the same interval takes no second sample.
    m.tick(TICK_INTERVAL_MS + 1);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
    m.tick(2 * TICK_INTERVAL_MS);
    assert_eq!(phase(&m), ActivityPhase::Waiting);
}

#[test]
fn waiting_running_waiting_needs_two_in_a_row() {
    let mut m = watched();
    step(&mut m, W, 1);
    step(&mut m, R, 2);
    step(&mut m, W, 3);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
    m.tick(4 * TICK_INTERVAL_MS);
    assert_eq!(phase(&m), ActivityPhase::Waiting);
}

#[test]
fn a_withdrawn_reading_resets_the_run() {
    let mut m = watched();
    step(&mut m, W, 1);
    step(&mut m, None, 2);
    step(&mut m, W, 3);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
}

#[test]
fn no_reading_never_fires_and_forecasts_nothing() {
    let mut m = watched();
    assert_eq!(m.next_deadline(0), None);
    for n in 1..6 {
        m.tick(n * TICK_INTERVAL_MS);
    }
    assert_eq!(phase(&m), ActivityPhase::Spawning);
    m.set_screen_reading(H, R);
    assert_eq!(m.next_deadline(0), None);
}

#[test]
fn a_running_reading_forecasts_only_the_reset_of_a_run() {
    let mut m = watched();
    step(&mut m, W, 1);
    m.set_screen_reading(H, R);
    // The run of one still has to be reset by a sample.
    assert_eq!(m.next_deadline(1_500), Some(2 * TICK_INTERVAL_MS));
    m.tick(2 * TICK_INTERVAL_MS);
    assert_eq!(m.next_deadline(2_000), None);
}

#[test]
fn the_forecast_names_the_second_sample() {
    let mut m = watched();
    m.set_screen_reading(H, W);
    // The first sample is due at once.
    assert_eq!(m.next_deadline(500), Some(500));
    m.tick(500);
    assert_eq!(m.next_deadline(500), Some(500 + TICK_INTERVAL_MS));
    m.tick(500 + TICK_INTERVAL_MS - 1);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
    m.tick(500 + TICK_INTERVAL_MS);
    assert_eq!(phase(&m), ActivityPhase::Waiting);
    // Settled: nothing more to wake for.
    assert_eq!(m.next_deadline(2_000), None);
}

#[test]
fn nothing_happens_once_the_phase_left_spawning() {
    let mut m = watched();
    step(&mut m, W, 1);
    m.record_output(H, Some("hi"), 1_100);
    assert_eq!(phase(&m), ActivityPhase::Running);
    m.set_screen_reading(H, W);
    m.drain_transitions();
    m.tick(2 * TICK_INTERVAL_MS);
    m.tick(3 * TICK_INTERVAL_MS);
    assert!(
        m.drain_transitions()
            .iter()
            .all(|t| t.source != TransitionSource::L2c3HermesReady)
    );
    assert_eq!(m.launch_deadline(H, 3_000), None);
}

#[test]
fn a_harness_without_a_watch_is_unaffected() {
    let mut m = PhaseMachine::new();
    m.spawned(H, 0);
    m.set_screen_reading(H, W);
    assert_eq!(m.next_deadline(0), None);
    m.tick(TICK_INTERVAL_MS);
    m.tick(2 * TICK_INTERVAL_MS);
    assert_eq!(phase(&m), ActivityPhase::Spawning);
}

#[test]
fn unwatching_and_forgetting_stop_the_sampling() {
    let mut m = watched();
    m.set_screen_reading(H, W);
    m.unwatch_launch_screen(H);
    assert_eq!(m.next_deadline(0), None);
    m.watch_launch_screen(H);
    m.forget(H);
    m.spawned(H, 0);
    m.set_screen_reading(H, W);
    assert_eq!(m.launch_deadline(H, 0), None);
}
