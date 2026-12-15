//! The terminal size a view last set on a harness, recorded on the record
//! (#842) so a daemon start with no view attached spawns at it, not 24x80.
//!
//! Only the size actually applied to the PTY from a view is noted (the size
//! owner's, from an ensure's attach or a resize), never a non-owner's
//! proposal and never the no-view default. A window drag reports many sizes a
//! second, so notes only mark a slot pending; the `skein-runner-reconcile`
//! worker writes them (`HarnessRunner::flush_sizes`): at most one write per
//! harness per [`MIN_WRITE_GAP`], the last size always lands, and a size equal
//! to the one already written (or already stored) writes nothing.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use skein_proto::rooms::{Harness, TermSize};

use super::{HarnessRunner, RUNNER_ORIGIN};
use crate::pty::clamp_size;

/// The shortest time between two record writes of one harness's size.
pub(super) const MIN_WRITE_GAP: Duration = Duration::from_secs(2);

/// Rows and columns used when nothing is stored.
pub(super) const DEFAULT_SIZE: (u16, u16) = (24, 80);

struct Slot {
    room_id: String,
    /// The latest size noted.
    size: (u16, u16),
    /// The size last handed out for writing.
    written: Option<(u16, u16)>,
    last_write: Option<Instant>,
}

impl Slot {
    fn dirty(&self) -> bool {
        Some(self.size) != self.written
    }
}

/// The pending sizes, per harness.
#[derive(Default)]
pub(super) struct ViewSizes {
    slots: Mutex<HashMap<String, Slot>>,
}

/// A size due for writing.
pub(super) struct DueSize {
    room_id: String,
    harness_id: String,
    size: (u16, u16),
}

impl ViewSizes {
    pub(super) fn note(&self, harness_id: &str, room_id: &str, size: (u16, u16)) {
        let mut slots = self.slots.lock();
        match slots.get_mut(harness_id) {
            Some(slot) => {
                room_id.clone_into(&mut slot.room_id);
                slot.size = size;
            }
            None => {
                slots.insert(
                    harness_id.to_owned(),
                    Slot {
                        room_id: room_id.to_owned(),
                        size,
                        written: None,
                        last_write: None,
                    },
                );
            }
        }
    }

    pub(super) fn forget(&self, harness_id: &str) {
        self.slots.lock().remove(harness_id);
    }

    /// The sizes whose turn has come, marked as handed out, and when the next
    /// pending one will be due.
    pub(super) fn take_due(&self, now: Instant) -> (Vec<DueSize>, Option<Instant>) {
        let mut due = Vec::new();
        let mut next: Option<Instant> = None;
        for (harness_id, slot) in self.slots.lock().iter_mut() {
            if !slot.dirty() {
                continue;
            }
            let at = slot.last_write.map_or(now, |t| t + MIN_WRITE_GAP);
            if at <= now {
                slot.written = Some(slot.size);
                slot.last_write = Some(now);
                due.push(DueSize {
                    room_id: slot.room_id.clone(),
                    harness_id: harness_id.clone(),
                    size: slot.size,
                });
            } else {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        }
        (due, next)
    }
}

impl HarnessRunner {
    /// A view set `size` on the PTY of `pty_id` (the owner's applied size).
    /// Cheap: only marks it pending and wakes the worker.
    pub fn note_view_size(&self, pty_id: &str, size: (u16, u16)) {
        let found = self
            .entries
            .lock()
            .iter()
            .find(|(_, r)| r.pty_id == pty_id)
            .map(|(h, r)| (h.clone(), r.room_id.clone()));
        if let Some((harness_id, room_id)) = found {
            self.note_harness_size(&harness_id, &room_id, size);
        }
    }

    /// A view attached with a size: if it is the owner, its applied size is
    /// the harness's last. `viewer` is `None` when no view size was given.
    pub(super) fn note_owner_size(
        &self,
        harness_id: &str,
        room_id: &str,
        pty_id: &str,
        viewer: Option<u64>,
    ) {
        if let Some(grid) = viewer.and_then(|id| self.pty.owner_size(pty_id, id)) {
            self.note_harness_size(harness_id, room_id, grid);
        }
    }

    /// Marks the size pending and wakes the worker for a size flush only: no
    /// room look, no start pass, so a resize drag costs a map write.
    pub(super) fn note_harness_size(&self, harness_id: &str, room_id: &str, size: (u16, u16)) {
        self.view_sizes.note(harness_id, room_id, size);
        self.poke.poke_size();
    }

    /// Write the sizes that are due into their records (field-level, origin
    /// [`RUNNER_ORIGIN`]; nothing when the record already holds it). Returns
    /// when the next pending one is due.
    pub(crate) fn flush_sizes(&self, now: Instant) -> Option<Instant> {
        let (due, next) = self.view_sizes.take_due(now);
        for DueSize {
            room_id,
            harness_id,
            size,
        } in due
        {
            let new = TermSize {
                rows: size.0,
                cols: size.1,
            };
            let result = self
                .store
                .edit_harness(RUNNER_ORIGIN, &room_id, &harness_id, |h| {
                    if h.last_size != Some(new) {
                        h.last_size = Some(new);
                    }
                });
            if let Err(e) = result {
                tracing::warn!(harness = %harness_id, error = %e, "harness runner: recording the view size failed");
            }
        }
        next
    }

    /// The size a spawn with no view size uses: the record's, raised to what
    /// the engine accepts, else 24x80.
    pub(super) fn spawn_size(req_rows: u16, req_cols: u16, harness: &Harness) -> (u16, u16) {
        if req_rows != 0 && req_cols != 0 {
            return (req_rows, req_cols);
        }
        harness
            .last_size
            .map_or(DEFAULT_SIZE, |s| clamp_size(s.rows, s.cols))
    }
}
