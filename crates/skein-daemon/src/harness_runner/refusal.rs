//! Refusals: what a refused start tells the room gate (#842), and the
//! re-check after a spawn.

use std::path::Path;

use skein_proto::rooms::{Harness, Room};

use super::{HarnessRunner, Refusal, lookup};

impl HarnessRunner {
    /// The records may have changed while a spawn ran (the room was archived,
    /// the harness removed, set to stopped); `reconcile` ran then, but found
    /// no entry yet.
    pub(super) fn refusal_after_spawn(&self, room_id: &str, harness_id: &str) -> Option<Refusal> {
        let rooms = self.store.rooms();
        match lookup(&rooms, room_id, harness_id) {
            Err(refusal) => Some(refusal),
            Ok((_, h, _)) if !h.wants_run() => Some(Refusal::Stopped),
            // `begin_shutdown` came while this was spawning. `stop_all` waits
            // for our gate, so it would stop this process anyway; stopping it
            // here too (under the gate, `entries` lock not held across the
            // kill) tells the caller it did not start.
            Ok(_) if self.is_shutting_down() => Some(Refusal::ShuttingDown),
            Ok(_) => None,
        }
    }

    /// A start was refused: forget the attempt and, for a folder or
    /// repository refusal, record the matching gate so the verdict is right
    /// even if the folder changed after the load.
    ///
    /// A gate refusal is not an applied attempt: the room's gate decides, and
    /// the reconcile starts the harness once it lifts (`start_wanted` skips
    /// gated rooms meanwhile). An archived room is never gated, and a
    /// harness's own folder that is not the room's says nothing about the
    /// room.
    pub(super) fn note_gate_refusal(&self, room: &Room, harness: &Harness, refusal: Refusal) {
        let Some(gate) = refusal.gate() else { return };
        self.applied.lock().remove(&harness.id);
        let own_folder = harness.cwd.as_deref().is_none_or(|h| {
            room.cwd
                .as_deref()
                .is_some_and(|r| Path::new(h) == Path::new(r))
        });
        let about_room = match refusal {
            Refusal::FolderMissing => own_folder,
            _ => true,
        };
        // A room with no folder is never gated (`note_refusal` checks too).
        if room.archived.is_none() && room.cwd.is_some() && about_room {
            crate::room_gate::note_refusal(
                &self.store,
                &room.id,
                gate,
                room.repo_identity.as_ref(),
            );
        }
    }
}
