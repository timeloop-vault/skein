//! The runner's side of a clean daemon stop (#798): which harnesses have a
//! live process, the one-way "shutting down" flag and stopping them all.
//!
//! Stopping itself writes nothing to the room store: `stop_harness` only
//! kills the process tree and sidecar and detaches the adapters, so every
//! record (`desiredRun`, `launch`, `sessionId`) stays as it was and the next
//! daemon start resumes exactly these harnesses. A spawn in flight when the
//! stop begins may still write back the session id it made, as any spawn
//! does.

use std::sync::atomic::Ordering;

use super::HarnessRunner;
use crate::harness_kind::HarnessKind;

/// A harness whose process has not exited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveHarness {
    pub harness_id: String,
    pub room_id: String,
    pub kind: HarnessKind,
}

impl HarnessRunner {
    /// The harnesses whose process is alive. An entry whose process exited
    /// (its pane shows the exit banner or a post-exit shell session that has
    /// ended) is not listed. Unordered.
    #[must_use]
    pub fn live_harnesses(&self) -> Vec<LiveHarness> {
        let entries: Vec<_> = self
            .entries
            .lock()
            .iter()
            .map(|(id, run)| {
                (
                    id.clone(),
                    run.pty_id.clone(),
                    run.room_id.clone(),
                    run.kind,
                )
            })
            .collect();
        let structured = self
            .structured
            .live()
            .into_iter()
            .map(|(harness_id, room_id)| LiveHarness {
                harness_id,
                room_id,
                kind: HarnessKind::Claude,
            });
        entries
            .into_iter()
            .filter(|(_, pty_id, _, _)| self.pty.is_alive(pty_id))
            .map(|(harness_id, _, room_id, kind)| LiveHarness {
                harness_id,
                room_id,
                kind,
            })
            .chain(structured)
            .collect()
    }

    /// From now on nothing starts: `ensure_running` refuses
    /// (`shutting_down`) and the reconcile starts nothing. Stopping still
    /// works. Never undone.
    pub fn begin_shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Stop every process the runner has, each through
    /// [`stop_harness`](Self::stop_harness) (whole process tree, sidecar,
    /// adapters). Writes no record. Returns how many were live (not yet
    /// exited) when asked. Call [`begin_shutdown`](Self::begin_shutdown)
    /// first, or a reconcile may start them again.
    ///
    /// A harness mid-spawn has no entry yet but does have a gate (taken
    /// before the shutdown check, held to the end of the spawn), so the gates
    /// are stopped too: `stop_harness` waits for that spawn and stops what it
    /// made. A spawn that takes its gate after the flag is set refuses.
    pub fn stop_all(&self) -> usize {
        let live = self.live_harnesses().len();
        let mut ids: Vec<String> = self.entries.lock().keys().cloned().collect();
        ids.extend(self.structured.ids());
        ids.extend(self.spawns.lock().keys().cloned());
        ids.sort();
        ids.dedup();
        for id in ids {
            self.stop_harness(&id);
            // A background stop of a structured session is bounded by the
            // session's own stop; skeind must not exit inside it.
            self.structured.join_reapers(&id);
        }
        live
    }
}
