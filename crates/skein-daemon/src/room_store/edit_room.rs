//! Field-level edits of room records under the store lock (#842).
//!
//! The daemon owns a room's `gate` and writes the repo backfill
//! (`repoRoot`, `repoIdentity`) after checking the disk; it does that here,
//! in place, so a client's whole-record put can never race it. Bookkeeping is
//! the one `edit_harness` uses: one revision bump per changed room, the
//! changed rows written, one `rooms-changed`, nothing at all when nothing
//! changed.

use std::time::Instant;

use skein_proto::room_mutations::RoomChange;
use skein_proto::rooms::Room;

use super::RoomStore;
use super::structural::room_key_eq;

impl RoomStore {
    /// Edit room records in place, under the store lock. `edit` is called
    /// once per stored room, in order; it changes only the fields it means
    /// to (never `id`, `harnesses` or `revision`: those are restored).
    /// Returns the number of rooms that changed.
    ///
    /// `edit` runs under the store lock: it must not call back into the
    /// store, must not block and must not touch the disk. It is for the
    /// load-time pass; use `edit_room` for a single record.
    pub fn edit_rooms(&self, origin: &str, edit: impl FnMut(&mut Room)) -> Result<usize, String> {
        let (count, snapshot) = self.edit_rooms_locked(origin, None, edit)?;
        self.notify_observers(snapshot);
        Ok(count)
    }

    /// The one-room form: `edit` runs only for that room. `Ok(false)` when
    /// the room is not stored or nothing changed. Same rules as
    /// [`Self::edit_rooms`].
    pub fn edit_room(
        &self,
        origin: &str,
        room_id: &str,
        edit: impl FnOnce(&mut Room),
    ) -> Result<bool, String> {
        let mut edit = Some(edit);
        let (count, snapshot) = self.edit_rooms_locked(origin, Some(room_id), |r: &mut Room| {
            if let Some(f) = edit.take() {
                f(r);
            }
        })?;
        self.notify_observers(snapshot);
        Ok(count > 0)
    }

    fn edit_rooms_locked(
        &self,
        origin: &str,
        only: Option<&str>,
        mut edit: impl FnMut(&mut Room),
    ) -> Result<(usize, Option<Vec<Room>>), String> {
        let mut st = self.shared.lock();
        if !st.loaded {
            return Err("rooms store not ready: no rooms load has succeeded yet".into());
        }
        let now = Instant::now();
        let mut structural = false;
        let mut touched: Vec<String> = Vec::new();
        for room in &mut st.rooms {
            if only.is_some_and(|id| room.id != id) {
                continue;
            }
            let before = room.clone();
            edit(room);
            // The edit may not touch what the store and the harness edits own.
            room.id.clone_from(&before.id);
            room.revision = before.revision;
            room.harnesses.clone_from(&before.harnesses);
            if serde_json::to_value(&before).ok() != serde_json::to_value(&*room).ok() {
                structural |= !room_key_eq(&before, room);
                touched.push(room.id.clone());
            }
        }
        if touched.is_empty() {
            // As in `apply`: an Ok must mean earlier changes are on disk.
            if st.is_dirty() {
                self.shared.persist_or_rearm(&mut st)?;
            }
            return Ok((0, None));
        }
        let mut changes = Vec::with_capacity(touched.len());
        for id in &touched {
            st.unmark_removed(id);
            st.mark_room(id);
            if let Some(room) = st.rooms.iter_mut().find(|r| r.id == *id) {
                room.revision += 1; // once per touched room per call (#756)
                changes.push(RoomChange::RoomPut { room: room.clone() });
            }
        }
        let count = touched.len();
        let snapshot = self.commit_changes(&mut st, origin, changes, structural, now)?;
        Ok((count, snapshot))
    }
}
