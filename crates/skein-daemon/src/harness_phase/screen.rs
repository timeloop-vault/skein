//! The activity tick's screen-phase rule (#623): how a harness's rendered
//! screen drives its running <-> waiting phase.
//!
//! A TUI that never goes byte-quiet (Hermes redraws a clock and a spinner
//! constantly) can't reach L2a idle or an L2b tail match, so its running <->
//! waiting comes from the rendered screen.
//!
//! The daemon reads the screen itself, from its own terminal engine, after
//! each frame cut (`screen_reader.rs`): [`PhaseMachine::set_screen_reading`]
//! stores the latest reading per harness and the tick uses the stored value
//! (one "read" per tick, the value is not consumed). `None` is "no reading".
//!
//! The Hermes launch stand-in (`launch_watch.rs`) samples the same stored
//! reading while the harness is still `spawning`; it is not part of this
//! rule.

use std::collections::HashMap;

use super::machine::PhaseMachine;
use super::types::{ActivityPhase, TransitionSource};

/// Consecutive identical readings needed before a transition: a torn
/// `ConPTY` frame must not flip the phase.
const CONFIRM_READS: u32 = 2;

/// A screen-owned waiting whose screen then stops being recognised (an
/// overlay, a picker, a resize) for this many ticks in a row is released to
/// `running`, so the ordinary L2a/L2b rules can take over. Without it the
/// phase would stay stuck at waiting while the agent works.
pub const SCREEN_UNKNOWN_RELEASE_TICKS: u32 = 5;

/// What the rendered screen says about the harness's turn:
/// `waiting` for the input prompt, `running` while a turn
/// is in flight, `unknown` when the screen was not positively recognised and
/// the caller falls back to the byte-stream heuristics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenReading {
    Waiting,
    Running,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Debounce {
    pub(super) reading: ScreenReading,
    /// Saturates at `CONFIRM_READS`: only `count < CONFIRM_READS` is ever
    /// tested, so a settled screen's step is a true no-op (`deadline.rs`).
    pub(super) count: u32,
    /// The activity phase this count was taken in; a change resets it.
    pub(super) phase: ActivityPhase,
}

impl Debounce {
    /// The entry one more identical sample leaves behind. Shared by the
    /// step and by the deadline forecast, so the two cannot drift apart.
    pub(super) fn next(prev: Option<&Self>, reading: ScreenReading, phase: ActivityPhase) -> Self {
        let count = match prev {
            Some(p) if p.reading == reading && p.phase == phase => (p.count + 1).min(CONFIRM_READS),
            _ => 1,
        };
        Self {
            reading,
            count,
            phase,
        }
    }

    /// Does this entry confirm the reading (`count >= CONFIRM_READS`)?
    pub(super) fn confirmed(self) -> bool {
        self.count >= CONFIRM_READS
    }
}

/// Per-harness screen-rule state: the stored readings, the debounce and the
/// ownership maps.
#[derive(Debug, Default)]
pub(super) struct ScreenState {
    /// The client's latest reading per harness (the injected reader's value).
    pub(super) readings: HashMap<String, ScreenReading>,
    pub(super) debounce: HashMap<String, Debounce>,
    /// `phase_since` of the waiting the screen rule set, per harness.
    pub(super) waiting_since: HashMap<String, i64>,
    /// Consecutive unrecognised ticks while the screen owns a waiting.
    pub(super) unknown_ticks: HashMap<String, u32>,
    /// When the screen step last ran per harness, and whether it claimed the
    /// harness (its return value). The rule counts one sample per
    /// `TICK_INTERVAL_MS`, so `tick` steps it at most that often and reuses
    /// the claim in between (`deadline.rs`).
    pub(super) last_step: HashMap<String, (i64, bool)>,
    /// Harnesses whose `waiting` reading stands in for the launch signal
    /// (`launch_watch.rs`); registered by the Hermes binding.
    pub(super) launch: HashMap<String, super::launch_watch::LaunchWatch>,
}

impl ScreenState {
    /// Drop the stored reading for `id`.
    pub(super) fn forget_reading(&mut self, id: &str) {
        self.readings.remove(id);
    }
}

impl PhaseMachine {
    /// Store the client's latest screen reading for `id`; `None` withdraws it
    /// (no client is reporting). Read by the next [`Self::tick`] only; it
    /// changes no phase by itself.
    pub fn set_screen_reading(&mut self, id: &str, reading: Option<ScreenReading>) {
        match reading {
            Some(r) => {
                self.screen.readings.insert(id.to_owned(), r);
            }
            None => self.screen.forget_reading(id),
        }
    }

    /// Is `id` in a `waiting` that the screen rule set (and still is that
    /// same waiting)? Output must not undo it; only the tick may.
    pub(super) fn is_screen_waiting(&self, id: &str) -> bool {
        self.get(id).is_some_and(|a| {
            a.phase == ActivityPhase::Waiting
                && self.screen.waiting_since.get(id) == Some(&a.phase_since)
        })
    }

    /// Drop the screen's claim on `id`'s waiting and its debounce state
    /// Also what `forget` calls; `forget` additionally drops the stored
    /// reading.
    pub(super) fn clear_screen_ownership(&mut self, id: &str) {
        self.screen.debounce.remove(id);
        self.screen.waiting_since.remove(id);
        self.screen.unknown_ticks.remove(id);
        self.screen.last_step.remove(id);
    }

    #[cfg(test)]
    pub(super) fn has_screen_state(&self, id: &str) -> bool {
        self.screen.readings.contains_key(id)
            || self.screen.debounce.contains_key(id)
            || self.screen.waiting_since.contains_key(id)
            || self.screen.unknown_ticks.contains_key(id)
    }

    /// Forget `id`: ownership, the stored reading and the launch watch.
    pub(super) fn forget_screen_phase(&mut self, id: &str) {
        self.clear_screen_ownership(id);
        self.screen.forget_reading(id);
        self.screen.launch.remove(id);
    }

    /// One non-authoritative harness's screen tick. Returns true when the
    /// screen gave a positive reading and the caller should skip L2a/L2b for
    /// this tick. No stored reading (`None`) is handled as an `unknown` one.
    pub(super) fn tick_screen_phase(&mut self, id: &str, now_ms: i64) -> bool {
        let Some(a_phase) = self.get(id).map(|a| a.phase) else {
            return false;
        };
        let screen_owns_waiting = self.is_screen_waiting(id);
        if a_phase != ActivityPhase::Running && !screen_owns_waiting {
            self.screen.debounce.remove(id);
            return false;
        }
        let reading = self
            .screen
            .readings
            .get(id)
            .copied()
            .unwrap_or(ScreenReading::Unknown);
        if reading == ScreenReading::Unknown {
            self.screen.debounce.remove(id);
            if !screen_owns_waiting {
                return false;
            }
            let n = self.screen.unknown_ticks.get(id).copied().unwrap_or(0) + 1;
            if n < SCREEN_UNKNOWN_RELEASE_TICKS {
                self.screen.unknown_ticks.insert(id.to_owned(), n);
                return true;
            }
            self.clear_screen_ownership(id);
            self.set_phase(
                id,
                ActivityPhase::Running,
                TransitionSource::L2bScreenCleared,
                now_ms,
            );
            return true;
        }
        self.screen.unknown_ticks.remove(id);
        let next = Debounce::next(self.screen.debounce.get(id), reading, a_phase);
        self.screen.debounce.insert(id.to_owned(), next);
        if !next.confirmed() {
            return true;
        }
        if a_phase == ActivityPhase::Running && reading == ScreenReading::Waiting {
            self.set_phase(
                id,
                ActivityPhase::Waiting,
                TransitionSource::L2bScreen,
                now_ms,
            );
            // `set_phase` replaces the record in TS, so re-read it for the
            // new phase_since.
            if let Some(next) = self.get(id).filter(|n| n.phase == ActivityPhase::Waiting) {
                let since = next.phase_since;
                self.screen.waiting_since.insert(id.to_owned(), since);
            }
            self.screen.debounce.remove(id);
        } else if screen_owns_waiting && reading == ScreenReading::Running {
            self.set_phase(
                id,
                ActivityPhase::Running,
                TransitionSource::L2bScreenCleared,
                now_ms,
            );
            self.clear_screen_ownership(id);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_confirming_reads_move_running_to_waiting() {
        let mut m = PhaseMachine::new();
        m.spawned("h", 0);
        m.record_output("h", Some("hi"), 100);
        assert_eq!(m.get("h").unwrap().phase, ActivityPhase::Running);
        m.set_screen_reading("h", Some(ScreenReading::Waiting));
        m.tick(1_000);
        assert_eq!(m.get("h").unwrap().phase, ActivityPhase::Running);
        m.tick(2_000);
        assert_eq!(m.get("h").unwrap().phase, ActivityPhase::Waiting);
        let last = m.drain_transitions().pop().unwrap();
        assert_eq!(last.source, TransitionSource::L2bScreen);
        assert!(m.is_screen_waiting("h"));
        m.forget("h");
        assert!(!m.is_screen_waiting("h"));
    }
}
