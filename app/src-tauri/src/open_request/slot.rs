//! The pending slot: the one latest-wins place every door (command line,
//! deep link, second launch) leaves its request, until the frontend takes it.

use std::path::PathBuf;

/// The path that arrived most recently and has not been taken yet.
/// A static rather than managed state because the single-instance
/// listener starts inside the plugin's own setup, before `setup()` has
/// managed anything — a second launch landing in that window must not
/// be dropped.
pub(super) static PENDING: parking_lot::Mutex<Option<Pending>> = parking_lot::const_mutex(None);

/// What is waiting in [`PENDING`]. One slot for both kinds, so the latest
/// request wins whichever door it came through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pending {
    /// A folder, resolved against the stored rooms at take time.
    Path(PathBuf),
    /// A room (and maybe a harness) named by id; the frontend resolves it.
    Room {
        room_id: String,
        harness_id: Option<String>,
        daemon_id: Option<String>,
    },
}

pub(super) fn set_pending(path: PathBuf) {
    tracing::info!(path = %path.display(), "open request received");
    *PENDING.lock() = Some(Pending::Path(path));
}

pub(super) fn set_pending_room(
    room_id: String,
    harness_id: Option<String>,
    daemon_id: Option<String>,
) {
    tracing::info!(room_id = %room_id, harness_id = ?harness_id, daemon_id = ?daemon_id, "open request received");
    *PENDING.lock() = Some(Pending::Room {
        room_id,
        harness_id,
        daemon_id,
    });
}

pub(super) fn take_pending() -> Option<Pending> {
    PENDING.lock().take()
}

/// Put a request back into the pending slot, but only if it is still
/// empty (#393). A caller reaches for this after a failed load, to give
/// the request back to whoever takes next — but a newer request may have
/// arrived while the load was in flight, and latest-wins means that one
/// keeps its spot rather than being clobbered by the older, failed one.
pub(super) fn restore_pending(request: Pending) {
    let mut pending = PENDING.lock();
    if pending.is_none() {
        *pending = Some(request);
    }
}
