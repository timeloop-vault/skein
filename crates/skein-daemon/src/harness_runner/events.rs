//! The runner's side of the client's event channels: the phase sinks the app
//! tees beside its own, and what happens to the adapters when a client's
//! channel goes away.

use super::HarnessRunner;
use super::gates::lookup;
use crate::harness_argv::runs_its_tool;
use crate::harness_phase::sinks::{ClaudePhaseSink, OpencodePhaseSink};

/// What identifies the opencode server a running process was spawned with:
/// the v1 port, or the v2 sidecar generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpencodeTarget {
    pub port: Option<u16>,
    pub sidecar_generation: Option<u64>,
}

impl OpencodeTarget {
    /// Does an attach to `port` / `sidecar_generation` rejoin the process this
    /// target describes (#854)? v2 by sidecar generation; v1 by port. An
    /// opencode TUI restarted from the post-exit shell (#517) listens on a
    /// new port, so it is a new process and gets its connect baseline.
    #[must_use]
    pub fn is_rejoin(self, port: u16, sidecar_generation: Option<u64>) -> bool {
        match (self.sidecar_generation, sidecar_generation) {
            (Some(ours), Some(theirs)) => ours == theirs,
            (None, None) => self.port == Some(port),
            _ => false,
        }
    }
}

impl HarnessRunner {
    /// The sink to put beside the client's own in `Tee::new(client, this)`
    /// when the client attaches its event channel: the new attach replaces
    /// the daemon's adapter and its sink with it (#732).
    #[must_use]
    pub fn claude_phase_sink(&self, harness_id: &str) -> ClaudePhaseSink {
        ClaudePhaseSink {
            service: std::sync::Arc::clone(&self.phase),
            harness_id: harness_id.to_owned(),
        }
    }

    /// When the harness's running process was spawned (epoch ms), `None`
    /// without one. A view's Claude attach settles its replay by it (#854).
    #[must_use]
    pub fn spawned_at_ms(&self, harness_id: &str) -> Option<u64> {
        self.entries
            .lock()
            .get(harness_id)
            .and_then(|run| run.spawn.spawned_at_ms)
    }

    /// The opencode server the running process was spawned with, `None`
    /// without a running entry. A view's opencode attach rejoins only an
    /// attach to this server (#854); another one is a new process.
    #[must_use]
    pub fn opencode_target(&self, harness_id: &str) -> Option<OpencodeTarget> {
        self.entries
            .lock()
            .get(harness_id)
            .map(|run| OpencodeTarget {
                port: run.spawn.opencode_port,
                sidecar_generation: run.spawn.sidecar_generation,
            })
    }

    /// [`claude_phase_sink`](Self::claude_phase_sink) for opencode.
    #[must_use]
    pub fn opencode_phase_sink(&self, harness_id: &str) -> OpencodePhaseSink {
        OpencodePhaseSink {
            service: std::sync::Arc::clone(&self.phase),
            harness_id: harness_id.to_owned(),
        }
    }

    /// A client that attached its own event channel through
    /// `claude_events_attach` / `opencode_events_attach` is going away. If the
    /// runner still has the harness its own no-op adapter replaces the
    /// client's, so action rows keep being written; otherwise the adapters
    /// are detached. Blocking, like `ensure_running`.
    pub fn release_events(&self, harness_id: &str) {
        // Under the gate, so a stop sent with the client's detach cannot
        // land between the entry check and the attach.
        let gate = self.spawn_gate(harness_id);
        {
            let _one_at_a_time = gate.lock();
            self.release_events_locked(harness_id);
        }
        self.prune_gate(harness_id, &gate);
    }

    fn release_events_locked(&self, harness_id: &str) {
        let Some(run) = self.entries.lock().get(harness_id).cloned() else {
            // A structured session (#937) has no PTY entry and its transcript
            // tail is the runner's own: a view's detach must not end it.
            if !self.structured.contains(harness_id) {
                self.adapters.detach_for_good(harness_id);
            }
            return;
        };
        // An exited process has nothing to tail.
        if !self.pty.is_alive(&run.pty_id) {
            self.adapters.detach_for_good(harness_id);
            return;
        }
        self.pause_point("release_events");
        let rooms = self.store.rooms();
        let record = lookup(&rooms, &run.room_id, harness_id).ok();
        let session = record.as_ref().and_then(|(_, h, _)| h.session_id.clone());
        let runs_tool = record.as_ref().is_some_and(|(_, h, _)| runs_its_tool(h));
        // Known limit: a v1 opencode uses the port of the spawn-time argv. If
        // the client re-pointed its adapter after an opencode restarted from
        // the post-exit shell (#517), the runner never learns the new port and
        // this re-attach tails the old one; the client re-points again on its
        // next attach. Likewise `shellClaim` is client-written and reaches the
        // store through the debounced autosave, so `runs_tool` may see a claim
        // that is not saved yet (no daemon tail until the next ensure/release;
        // a view's tee covers the phase meanwhile) or one already released
        // (the old transcript is tailed for the debounce window).
        self.attach_adapters(harness_id, &run, session.as_deref(), false, runs_tool);
        // `reconcile` takes no gate and may have stopped it meanwhile.
        if !self.entries.lock().contains_key(harness_id) {
            self.adapters.detach_for_good(harness_id);
        }
    }
}
