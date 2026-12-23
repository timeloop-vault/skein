//! Rebuilds missing Claude `api_usage` rows from the transcripts Skein can
//! tie to a harness (#343). It runs once, in the background, after the rooms
//! are loaded; [`UsageRebuild::run`] can also be called again at any time,
//! since it only writes what is missing.
//!
//! The last response of a recently written file is deferred to the live
//! tail, which may no longer be watching it, so a pass that deferred
//! anything does not mark itself done: the one-off thread waits for those
//! files to settle, runs once more and then sets the marker. A failed run
//! sets no marker.
//!
//! It emits no events and leaves review baselines alone. Rows written for a
//! room deleted while the pass runs are skipped where seen; any that slip
//! through are removed by the boot orphan sweep.

mod harnesses;
mod opencode_costs;
mod pass;
mod status;
pub(crate) mod transcript;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::db::Database;
use crate::room_store::RoomStore;

/// The version of the pass recorded once it completes.
pub(crate) const VERSION: u32 = 1;
/// How long after the rooms load the one-off pass starts.
const START_DELAY: Duration = Duration::from_mins(1);
/// The longest pause after one session file.
const MAX_SLEEP: Duration = Duration::from_secs(2);
/// How long the one-off thread waits before its second pass: long enough for
/// every file the first one deferred to have settled, if it stays quiet.
const SETTLE_WAIT: Duration = Duration::from_millis(transcript::SETTLED_MS.unsigned_abs() + 60_000);

/// What one pass did. Counts only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageRebuildReport {
    pub harnesses: usize,
    /// Session transcripts that belong to at least one harness.
    pub transcripts: usize,
    pub rows_written: usize,
    /// Transcript files (subagent files included) that could not be opened.
    pub unreadable_files: usize,
    /// Transcript files whose last response was left to the live tail.
    pub deferred: usize,
    /// Harnesses saved with `incomplete` set: the field that counts gaps.
    /// A `transcript_missing` harness with all its usage recorded is not one.
    pub incomplete: usize,
}

/// The pass over one daemon's database and rooms.
pub struct UsageRebuild {
    db: Arc<Database>,
    rooms: Arc<RoomStore>,
    running: AtomicBool,
}

/// Clears the running flag however the pass ends, a panic included.
struct Running<'a>(&'a AtomicBool);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl UsageRebuild {
    #[must_use]
    pub fn new(db: Arc<Database>, rooms: Arc<RoomStore>) -> Self {
        Self {
            db,
            rooms,
            running: AtomicBool::new(false),
        }
    }

    /// Run the pass now over the transcripts under `home`, whether or not it
    /// has completed before. Blocking. Marks the pass done if it covered a
    /// harness and deferred nothing.
    ///
    /// # Errors
    /// A pass is already running, the rooms are not loaded, or the database
    /// failed; in the last case the pass is not marked done.
    pub fn run(&self, home: &Path) -> Result<UsageRebuildReport, String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Err("a usage rebuild is already running".into());
        }
        let _running = Running(&self.running);
        let rooms = self
            .rooms
            .rooms_if_loaded()
            .ok_or("the rooms are not loaded")?;
        let room_alive = |room_id: &str| self.rooms.has_room(room_id);
        let report = pass::rebuild(
            &self.db,
            &rooms,
            home,
            crate::review::now_ms(),
            pass::Pace {
                max_sleep: MAX_SLEEP,
            },
            &room_alive,
        )?;
        if report.harnesses > 0 && report.deferred == 0 {
            self.mark_done()?;
        }
        Ok(report)
    }

    fn mark_done(&self) -> Result<(), String> {
        self.db
            .mark_usage_rebuild_done(VERSION, crate::review::now_ms())
    }

    /// Start the one-off passes on their own thread, after a delay: first the
    /// opencode cost repair (#1117), then the rebuild. Each has its own
    /// marker and does nothing once it has completed.
    pub fn spawn_once(self: &Arc<Self>) {
        let this = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("skein-usage-rebuild".into())
            .spawn(move || {
                std::thread::sleep(START_DELAY);
                let store = crate::resume::opencode_db_path();
                this.run_once(store.as_deref(), std::thread::sleep);
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "usage rebuild: could not start the thread");
        }
    }

    fn run_once(&self, opencode_db: Option<&Path>, wait: impl FnOnce(Duration)) {
        opencode_costs::run_if_due(&self.db, opencode_db);
        self.run_if_due(wait);
    }

    fn run_if_due(&self, wait: impl FnOnce(Duration)) {
        match self.db.usage_rebuild_done(VERSION) {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(error = %e, "usage rebuild: could not read its marker");
                return;
            }
        }
        let Some(home) = crate::spawn_env::state::home_dir() else {
            tracing::warn!("usage rebuild: no home directory");
            return;
        };
        if let Err(e) = self.run_and_settle(&home, wait) {
            tracing::warn!(error = %e, "usage rebuild failed");
        }
    }

    /// One pass, and when it deferred anything a second one after `wait`,
    /// which marks the pass done whatever it defers: a file still being
    /// written then has a live tail that closes it.
    fn run_and_settle(&self, home: &Path, wait: impl FnOnce(Duration)) -> Result<(), String> {
        let first = self.run(home)?;
        log_finished(&first);
        if first.deferred == 0 {
            return Ok(());
        }
        wait(SETTLE_WAIT);
        let second = self.run(home)?;
        log_finished(&second);
        if second.harnesses > 0 {
            self.mark_done()?;
        }
        Ok(())
    }
}

fn log_finished(r: &UsageRebuildReport) {
    tracing::info!(
        harnesses = r.harnesses,
        transcripts = r.transcripts,
        rows_written = r.rows_written,
        unreadable_files = r.unreadable_files,
        deferred = r.deferred,
        incomplete = r.incomplete,
        "usage rebuild finished"
    );
}
