//! The Hermes launch stand-in, driven by the daemon's stored screen reading.
//!
//! Hermes fires no hook at launch (the first is at the first prompt), so the
//! 15 s launch-silent watchdog would degrade every idle-at-launch Hermes.
//! While the harness is `spawning`, the rendered `ready` status line stands in
//! as the launch signal: the stored reading (`screen.rs`) is `waiting` on
//! [`LAUNCH_READY_READS`] samples in a row. A sample is taken at most once per
//! `TICK_INTERVAL_MS`; the stored value is sampled, not consumed, because the
//! reader delivers a reading only when it changes.
//!
//! The Hermes translator registers a harness here when its binding attaches
//! and drops it when the binding detaches. The tick step and the deadline
//! forecast both go through [`LaunchWatch::sample`], so they cannot drift.

use super::constants::TICK_INTERVAL_MS;
use super::machine::PhaseMachine;
use super::screen::ScreenReading;
use super::types::{ActivityPhase, TransitionSource};

/// Consecutive `ready` screen readings that stand in for a launch signal.
pub(super) const LAUNCH_READY_READS: u32 = 2;

/// One watched harness: the run of `waiting` samples so far and when the last
/// sample was taken.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct LaunchWatch {
    reads: u32,
    last_at: Option<i64>,
}

impl LaunchWatch {
    /// The watch one more sample of `reading` leaves behind. Shared by the
    /// step and by the forecast.
    fn sample(self, reading: Option<ScreenReading>, now_ms: i64) -> Self {
        Self {
            reads: if reading == Some(ScreenReading::Waiting) {
                self.reads + 1
            } else {
                0
            },
            last_at: Some(now_ms),
        }
    }

    /// Would a sample of `reading` change anything? A harness that is not
    /// reading `waiting` and has no run to reset has nothing pending.
    fn pending(self, reading: Option<ScreenReading>) -> bool {
        reading == Some(ScreenReading::Waiting) || self.reads > 0
    }

    /// When the next sample is due, if one would change anything.
    pub(super) fn next_sample_at(self, reading: Option<ScreenReading>, now_ms: i64) -> Option<i64> {
        self.pending(reading).then(|| {
            self.last_at
                .map_or(now_ms, |at| at.saturating_add(TICK_INTERVAL_MS))
        })
    }
}

impl PhaseMachine {
    /// Start watching `id`'s screen for the launch stand-in (the Hermes
    /// binding attached). Resets any run in progress.
    pub(super) fn watch_launch_screen(&mut self, id: &str) {
        self.screen
            .launch
            .insert(id.to_owned(), LaunchWatch::default());
    }

    /// Stop watching `id` (the binding detached).
    pub(super) fn unwatch_launch_screen(&mut self, id: &str) {
        self.screen.launch.remove(id);
    }

    /// The forecast half: when the next launch sample of `id` is due, if the
    /// harness is `spawning`, watched, and a sample would change anything.
    pub(super) fn launch_deadline(&self, id: &str, now_ms: i64) -> Option<i64> {
        let watch = self.screen.launch.get(id)?;
        if self.get(id)?.phase != ActivityPhase::Spawning {
            return None;
        }
        watch.next_sample_at(self.screen.readings.get(id).copied(), now_ms)
    }

    /// The step half, called from `tick` for every harness: take a sample when
    /// one is due and fire the launch signal on the second `waiting` in a row.
    pub(super) fn tick_launch_screen(&mut self, id: &str, now_ms: i64) {
        let Some(due) = self.launch_deadline(id, now_ms) else {
            return;
        };
        if due > now_ms {
            return;
        }
        let reading = self.screen.readings.get(id).copied();
        let Some(watch) = self.screen.launch.get(id).copied() else {
            return;
        };
        let next = watch.sample(reading, now_ms);
        if next.reads >= LAUNCH_READY_READS {
            self.screen.launch.remove(id);
            self.note_launch_signal(id, TransitionSource::L2c3HermesReady, now_ms);
        } else {
            self.screen.launch.insert(id.to_owned(), next);
        }
    }
}
