//! The daemon's rooms load (#731, #785): the stored rows into the `RoomStore`,
//! and then a poke to the runner's worker. The one-time normalisation of
//! old records is `RoomStore::load_with`'s (`room_store::normalize`), so
//! this has no barrier, no plan and no process check; the spawn derives
//! everything else from the record (#752).

use std::sync::Arc;

use crate::db::{Database, LoadOutcome};
use crate::room_store::RoomStore;

/// Loads the rooms and arms the runner's worker.
pub struct RoomsLoader {
    /// Called after every successful load, with rooms or without (#759, #956):
    /// the runner's `request_reconcile`, which only pokes its worker, so the
    /// load never waits for a spawn.
    ready: Arc<dyn Fn() + Send + Sync>,
}

impl RoomsLoader {
    #[must_use]
    pub fn new(ready: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self { ready }
    }

    /// Start with no client (#759): the load a client's `db_load_rooms` runs,
    /// result dropped. Afterwards the runner's worker starts every open
    /// room's harnesses. Safe before, after or beside a client's load: a
    /// harness is started at most once per record spec.
    ///
    /// # Errors
    /// The underlying load failed.
    pub fn start_rooms(&self, db: &Arc<Database>, store: &RoomStore) -> Result<(), String> {
        self.load_rooms(db, store).map(|_| ())
    }

    /// [`crate::rooms::load_rooms`], then a poke to the runner's worker. The
    /// poke also asks the worker to judge every room's folder (#842), on its
    /// own thread: the load does no disk or git work for it.
    /// A load with no rooms pokes too (#956): a daemon that boots with no
    /// rooms must still start what the worker alone starts (a front end
    /// switch, a restart). A failed load pokes nothing. The poke is cheap and
    /// the worker's pass is a no-op for what it has already applied, so every
    /// load may repeat it.
    ///
    /// # Errors
    /// The underlying load failed.
    pub fn load_rooms(&self, db: &Arc<Database>, store: &RoomStore) -> Result<LoadOutcome, String> {
        let outcome = crate::rooms::load_rooms(db, store)?;
        (self.ready)();
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests;
