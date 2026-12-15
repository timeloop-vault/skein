//! The daemon's in-memory, authoritative copy of the room records (#729).
//!
//! Clients send [`RoomMutation`]s through [`RoomStore::apply`]; the store
//! applies them in order, broadcasts one [`RoomsChanged`] event, and writes
//! per row: structural batches at once, everything else debounced.
//!
//! Lock order: the store lock, then the db connection lock inside
//! `write_room_rows`; never the reverse. Events are emitted under the store
//! lock so they leave in apply order.

mod apply;
mod commands;
mod edit;
mod edit_room;
pub mod normalize;
mod persist;
mod structural;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Instant;

use skein_proto::room_commands::{RefusedCommand, RoomCommand, RoomRevision, RoomsExecuteOutcome};
use skein_proto::room_mutations::{
    ROOMS_CHANGED_EVENT, RoomChange, RoomMutation, RoomsApplyOutcome, RoomsChanged, SkippedMutation,
};
use skein_proto::rooms::{Harness, Room};

use crate::db::{Database, LoadOutcome};
use crate::event_sink::{self, SharedEventSink};

pub use persist::{ROOMS_PERSIST_DELAY, ROOMS_PERSIST_MAX_WAIT, persist_deadline};
use persist::{Shared, spawn_driver};

/// Called after a batch that changed something, with the rooms as that batch
/// left them, and never under the store lock (see [`RoomStore::observe`]).
type Observer = Box<dyn Fn(&[Room]) + Send + Sync>;

/// What [`RoomStore::run_batch`] reports back to `apply` and `execute`.
struct Batch {
    /// `(index, reason)` of each item that was not applied.
    refused: Vec<(usize, &'static str)>,
    /// Each touched room's revision after the batch.
    revisions: Vec<(String, u64)>,
    /// The rooms to show the observers.
    snapshot: Option<Vec<Room>>,
}

pub struct RoomStore {
    shared: Arc<Shared>,
    observers: parking_lot::RwLock<Vec<Observer>>,
}

impl RoomStore {
    #[must_use]
    pub fn new(db: Arc<Database>, events: SharedEventSink) -> Arc<Self> {
        Self::with_delays(db, events, ROOMS_PERSIST_DELAY, ROOMS_PERSIST_MAX_WAIT)
    }

    /// [`Self::new`] with explicit debounce timing; tests use a very long
    /// delay so the background write cannot fire mid-assertion.
    #[must_use]
    pub(crate) fn with_delays(
        db: Arc<Database>,
        events: SharedEventSink,
        delay: std::time::Duration,
        max_wait: std::time::Duration,
    ) -> Arc<Self> {
        let shared = Arc::new(Shared {
            state: std::sync::Mutex::new(persist::State::default()),
            wake: std::sync::Condvar::new(),
            db,
            events,
            delay,
            max_wait,
        });
        spawn_driver(Arc::clone(&shared));
        Arc::new(Self {
            shared,
            observers: parking_lot::RwLock::new(Vec::new()),
        })
    }

    /// Register a callback run after every `apply` that changed something
    /// (#731: the harness runner stops what the records no longer want).
    ///
    /// It runs on the applying thread, after the store lock is released, so
    /// it may call `rooms()` or do slow work, and may even call `apply`
    /// itself (observers then run again, so it must converge). It sees the
    /// snapshot taken under the lock, not a re-read. Two concurrent applies
    /// can run their observers in either order.
    pub fn observe(&self, f: impl Fn(&[Room]) + Send + Sync + 'static) {
        self.observers.write().push(Box::new(f));
    }

    /// Persist anything dirty, then run `load` and install its rooms, all
    /// under the store lock so no `apply` can commit between the read and
    /// the replace. A persist failure returns before `load` runs, so a
    /// load-once latch inside it is not consumed. Returns the loader's
    /// outcome.
    ///
    /// The first fill of the process also normalises the loaded rooms
    /// ([`normalize::normalize_loaded`], #785), so the store and the outcome
    /// hold the normalised rooms; later loads never do, or a shell the user
    /// started in this process would be undone by a reload. The changed rooms
    /// are written at once. A failed write does not fail the load: they stay
    /// dirty and the debounced write retries. No event and no revision bump:
    /// no client has a baseline before the first fill. No observer runs here.
    pub fn load_with(
        &self,
        load: impl FnOnce() -> Result<LoadOutcome, String>,
    ) -> Result<LoadOutcome, String> {
        let mut st = self.shared.lock();
        let first_fill = !st.loaded;
        if !first_fill {
            self.shared.persist_or_rearm(&mut st)?;
        }
        let mut outcome = load()?;
        let changed = if first_fill {
            normalize::normalize_loaded(&mut outcome.rooms)
        } else {
            Vec::new()
        };
        st.clear_dirty();
        st.rooms.clone_from(&outcome.rooms);
        st.loaded = true;
        if !changed.is_empty() {
            for id in &changed {
                st.mark_room(id);
            }
            if let Err(e) = self.shared.persist_or_rearm(&mut st) {
                tracing::error!(error = %e, rooms = changed.len(), "room_store: writing the normalised rooms failed; retrying in the background");
            }
        }
        // Under the same lock as the install, so the seq is valid for these rooms.
        outcome.seq = self.shared.events.current_seq();
        Ok(outcome)
    }

    /// Replace the in-memory list and mark the store loaded. For tests and
    /// first fills only: the caller read `rooms` outside the lock, so use
    /// [`Self::load_with`] wherever `apply` can run concurrently. Anything
    /// still dirty is persisted first; if that fails the list is untouched.
    pub fn fill(&self, rooms: Vec<Room>) -> Result<(), String> {
        let mut st = self.shared.lock();
        if st.loaded {
            self.shared.persist(&mut st)?;
        }
        st.clear_dirty();
        st.rooms = rooms;
        st.loaded = true;
        Ok(())
    }

    /// Apply a batch in order. Refused wholesale until [`Self::fill`] ran.
    /// Daemon-owned harness fields (see `apply::keep_daemon_owned`) are not
    /// changed by a put; use [`Self::edit_harness`] for those.
    pub fn apply(
        &self,
        origin: &str,
        mutations: Vec<RoomMutation>,
    ) -> Result<RoomsApplyOutcome, String> {
        let (outcome, snapshot) = self.apply_locked(origin, mutations)?;
        // The store lock is gone by here: an observer may block or re-enter.
        self.notify_observers(snapshot);
        Ok(outcome)
    }

    /// The body of [`Self::apply`], returning also the rooms to show the
    /// observers (taken under the lock, only when there is an observer and
    /// the batch changed something).
    fn apply_locked(
        &self,
        origin: &str,
        mutations: Vec<RoomMutation>,
    ) -> Result<(RoomsApplyOutcome, Option<Vec<Room>>), String> {
        let batch = self.run_batch(origin, mutations, apply::apply_one)?;
        let skipped = batch
            .refused
            .into_iter()
            .map(|(index, reason)| SkippedMutation {
                index,
                reason: reason.to_owned(),
            })
            .collect();
        Ok((RoomsApplyOutcome { skipped }, batch.snapshot))
    }

    /// Execute a batch of intent commands in order (#756). Refused wholesale
    /// until the store is loaded; a refused command is reported by index and
    /// the rest still run. One `RoomsChanged` event, structural persist or
    /// debounce and observers as in [`Self::apply`].
    pub fn execute(
        &self,
        origin: &str,
        commands: Vec<RoomCommand>,
    ) -> Result<RoomsExecuteOutcome, String> {
        let ctx = commands::Ctx {
            now_ms: commands::now_ms(),
        };
        let batch = self.run_batch(origin, commands, |rooms, c| {
            commands::execute_one(rooms, c, &ctx)
        })?;
        self.notify_observers(batch.snapshot);
        Ok(RoomsExecuteOutcome {
            refused: batch
                .refused
                .into_iter()
                .map(|(index, reason)| RefusedCommand {
                    index,
                    reason: reason.to_owned(),
                })
                .collect(),
            revisions: batch
                .revisions
                .into_iter()
                .map(|(room_id, revision)| RoomRevision { room_id, revision })
                .collect(),
        })
    }

    /// The batch loop shared by `apply` and `execute`: runs `one` per item
    /// under the store lock, bumps the revision of every touched room once,
    /// emits the one event and persists.
    fn run_batch<T>(
        &self,
        origin: &str,
        items: Vec<T>,
        mut one: impl FnMut(&mut Vec<Room>, T) -> Result<apply::Applied, &'static str>,
    ) -> Result<Batch, String> {
        let mut st = self.shared.lock();
        if !st.loaded {
            return Err("rooms store not ready: no rooms load has succeeded yet".into());
        }
        let now = Instant::now();
        let mut refused: Vec<(usize, &'static str)> = Vec::new();
        let mut touched: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        let mut order = false;
        let mut structural = false;
        for (index, m) in items.into_iter().enumerate() {
            match one(&mut st.rooms, m) {
                Err(reason) => refused.push((index, reason)),
                Ok(a) => {
                    order |= a.order;
                    structural |= a.structural;
                    if let Some(id) = a.touched {
                        st.unmark_removed(&id);
                        st.mark_room(&id);
                        removed.retain(|r| *r != id);
                        if !touched.contains(&id) {
                            touched.push(id);
                        }
                    }
                    if let Some(id) = a.removed {
                        st.mark_removed(&id);
                        touched.retain(|t| *t != id);
                        if !removed.contains(&id) {
                            removed.push(id);
                        }
                    }
                }
            }
        }
        let mut changes: Vec<RoomChange> = removed
            .into_iter()
            .map(|room_id| RoomChange::RoomRemoved { room_id })
            .collect();
        let mut revisions = Vec::with_capacity(touched.len());
        for id in &touched {
            // The one bump per touched room per batch, before the clone, so
            // the event and the persisted row carry the new revision.
            if let Some(room) = st.rooms.iter_mut().find(|r| r.id == *id) {
                room.revision += 1;
                revisions.push((id.clone(), room.revision));
                changes.push(RoomChange::RoomPut { room: room.clone() });
            }
        }
        if order {
            st.order_dirty = true;
            changes.push(RoomChange::RoomsOrder {
                room_ids: st.rooms.iter().map(|r| r.id.clone()).collect(),
            });
        }
        if changes.is_empty() {
            // A retry of mutations whose first attempt failed to persist is
            // answered as skipped; an Ok must still mean the earlier change
            // is on disk, so write anything left dirty now.
            if st.is_dirty() {
                self.shared.persist_or_rearm(&mut st)?;
            }
            return Ok(Batch {
                refused,
                revisions,
                snapshot: None,
            });
        }
        let snapshot = self.commit_changes(&mut st, origin, changes, structural, now)?;
        Ok(Batch {
            refused,
            revisions,
            snapshot,
        })
    }

    /// The shared tail of a batch that changed something, under the store
    /// lock: the debounce mark, the observer snapshot, the one event, and
    /// then an immediate persist (structural) or a wake of the driver.
    fn commit_changes(
        &self,
        st: &mut persist::State,
        origin: &str,
        changes: Vec<RoomChange>,
        structural: bool,
        now: Instant,
    ) -> Result<Option<Vec<Room>>, String> {
        st.mark_dirty(now);
        let snapshot = (!self.observers.read().is_empty()).then(|| st.rooms.clone());
        let payload = RoomsChanged {
            origin: origin.to_owned(),
            changes,
            seq: 0,
        };
        if let Err(e) = event_sink::emit(self.shared.events.as_ref(), ROOMS_CHANGED_EVENT, &payload)
        {
            tracing::warn!(error = %e, "room_store: rooms-changed emit failed");
        }
        if structural {
            self.shared.persist_or_rearm(st)?;
        } else {
            self.shared.wake.notify_all();
        }
        Ok(snapshot)
    }

    /// Run the observers on a snapshot, after the store lock is gone.
    fn notify_observers(&self, snapshot: Option<Vec<Room>>) {
        if let Some(rooms) = snapshot {
            for observer in self.observers.read().iter() {
                observer(&rooms);
            }
        }
    }

    /// Persist everything dirty now.
    pub fn flush(&self) -> Result<(), String> {
        let mut st = self.shared.lock();
        self.shared.persist(&mut st)
    }

    /// A snapshot of the rooms in order.
    #[must_use]
    pub fn rooms(&self) -> Vec<Room> {
        self.shared.lock().rooms.clone()
    }

    /// The rooms in order, or `None` while the store has not been loaded
    /// (a read-only peek: nothing is loaded or persisted).
    #[must_use]
    pub fn rooms_if_loaded(&self) -> Option<Vec<Room>> {
        let st = self.shared.lock();
        st.loaded.then(|| st.rooms.clone())
    }

    /// The rooms and the event seq they are valid at, under ONE acquisition
    /// of the store lock. `commit_changes` emits `rooms-changed` under the
    /// same lock, so every event with a seq at or below the returned one is
    /// reflected in the rooms and every later one is not: snapshot plus the
    /// events with a higher seq reproduces the store (#757).
    #[must_use]
    pub fn snapshot(&self) -> (Vec<Room>, u64) {
        let st = self.shared.lock();
        (st.rooms.clone(), self.shared.events.current_seq())
    }

    /// `(session id, cwd)` of the wanted harnesses that have a session id, for
    /// the transcript sampler (#732). The cwd is the harness's own folder, else
    /// the room's (what the spawn used). Only those strings are cloned, and the
    /// store lock is released before the caller touches a file.
    #[must_use]
    pub fn session_sources(
        &self,
        wanted: &std::collections::HashSet<String>,
    ) -> std::collections::HashMap<String, (String, String)> {
        let st = self.shared.lock();
        let mut out = std::collections::HashMap::new();
        for room in &st.rooms {
            for h in room.harnesses.iter().filter(|h| wanted.contains(&h.id)) {
                let cwd = h.cwd.as_ref().or(room.cwd.as_ref());
                if let (Some(sid), Some(cwd)) = (h.session_id.as_ref(), cwd) {
                    out.insert(h.id.clone(), (sid.clone(), cwd.clone()));
                }
            }
        }
        out
    }

    /// A harness's room id and record by harness id alone, cloned (#733).
    #[must_use]
    pub fn find_harness(&self, harness_id: &str) -> Option<(String, Harness)> {
        self.shared.lock().rooms.iter().find_map(|r| {
            r.harnesses
                .iter()
                .find(|h| h.id == harness_id)
                .map(|h| (r.id.clone(), h.clone()))
        })
    }

    /// One harness's record, cloned alone (not the room list).
    #[must_use]
    pub fn harness_record(&self, room_id: &str, harness_id: &str) -> Option<Harness> {
        self.shared
            .lock()
            .rooms
            .iter()
            .find(|r| r.id == room_id)
            .and_then(|r| r.harnesses.iter().find(|h| h.id == harness_id))
            .cloned()
    }
}

impl Drop for RoomStore {
    fn drop(&mut self) {
        let mut st = self.shared.lock();
        st.shutdown = true;
        if st.loaded
            && let Err(e) = self.shared.persist(&mut st)
        {
            tracing::warn!(error = %e, "room_store: final persist failed");
        }
        drop(st);
        self.shared.wake.notify_all();
    }
}
