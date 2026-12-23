//! #1080: an Enter that submits no prompt (an empty slash command, a menu key)
//! makes Claude write no transcript file at all, so the #259 watchdog it armed
//! must not take that silence for a dead tail.
//!
//! The rule applies only to a watchdog armed by a typed Enter
//! ([`PhaseMachine::record_input`]) on a harness whose CLI reported its launch.
//! At expiry the service asks a [`TranscriptProbe`] whether the session has a
//! transcript anywhere; only a definite "no" stands the watchdog down. The
//! probe touches the file system, so it runs with the service lock released,
//! just before the tick that would otherwise degrade the harness.

use std::sync::Arc;

use super::constants::ADAPTER_SILENT_AFTER_MS;
use super::machine::PhaseMachine;
use super::service::PhaseService;

/// Harness id to "does its Claude session have a transcript file anywhere?".
/// `None` = cannot tell (not a Claude harness, no known session, an error).
pub type TranscriptProbe = Arc<dyn Fn(&str) -> Option<bool> + Send + Sync>;

impl PhaseMachine {
    /// `(id, armed at)` of the harnesses whose typed-Enter watchdog is at or
    /// past its expiry and may be stood down.
    #[must_use]
    pub(super) fn typed_silence_due(&self, now_ms: i64) -> Vec<(String, i64)> {
        self.order
            .iter()
            .filter_map(|id| {
                let a = self.store.get(id)?;
                let at = a.prompt_submitted_at?;
                (a.authoritative
                    && !a.adapter_heard
                    && a.armed_by_typing
                    && a.launch_signal_at.is_some()
                    && now_ms - at >= ADAPTER_SILENT_AFTER_MS)
                    .then(|| (id.clone(), at))
            })
            .collect()
    }

    /// The Enter that armed the watchdog at `armed_at` wrote no transcript:
    /// disarm it, so a later Enter can arm again. Does nothing if anything
    /// moved since [`Self::typed_silence_due`] (the adapter spoke, a seam
    /// submit took the arm over, a respawn).
    pub(super) fn stand_down_unanswered_enter(&mut self, id: &str, armed_at: i64) {
        let Some(cur) = self.store.get_mut(id) else {
            return;
        };
        if cur.prompt_submitted_at != Some(armed_at)
            || !cur.armed_by_typing
            || cur.adapter_heard
            || cur.adapter_silent
        {
            return;
        }
        cur.prompt_submitted_at = None;
        cur.armed_by_typing = false;
        tracing::info!(
            target: "skein::activity",
            "[skein] harness {id}: an Enter wrote no transcript; silent-adapter watchdog stood down (#1080)"
        );
    }
}

impl PhaseService {
    /// Install the probe, once. Without one nothing is ever stood down.
    pub(crate) fn set_transcript_probe(&self, probe: TranscriptProbe) {
        if self.transcript_probe.set(probe).is_err() {
            tracing::warn!(target: "skein::activity", "transcript probe already set");
        }
    }

    /// Run before a tick at `now`, so the tick degrades only what this left
    /// armed. The lock is not held while probing.
    pub(super) fn stand_down_typed_silence(&self, now: i64) {
        let Some(probe) = self.transcript_probe.get() else {
            return;
        };
        let due = self.lock().machine.typed_silence_due(now);
        for (id, armed_at) in due {
            if probe(&id) == Some(false) {
                self.lock()
                    .machine
                    .stand_down_unanswered_enter(&id, armed_at);
            }
        }
    }
}
