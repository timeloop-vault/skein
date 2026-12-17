//! Taking the pending request and resolving it against the stored rooms.

use skein_proto::Request;
use skein_proto::request::RoomsRequest;
use tauri::Url;

use super::link::{LinkAction, link_action};
use super::resolve::{OpenTarget, resolve};
#[cfg(test)]
use super::slot::take_pending;
use super::slot::{Pending, restore_pending};
use crate::commands::link::call_json;
use crate::daemon_conn::DaemonSet;
use crate::db::Room;

/// Take the pending request, if any, and resolve it via `load_rooms`.
/// `None` when nothing was pending. On a load failure the path is *not*
/// lost (#393): it is logged and handed back to [`restore_pending`], and
/// the error is returned so the caller can retry — a wholesale rooms-load
/// failure must not silently drop the folder the user asked to open.
#[cfg(test)]
pub(super) fn take_and_resolve(
    load_rooms: impl FnOnce() -> Result<Vec<Room>, String>,
) -> Result<Option<OpenTarget>, String> {
    resolve_taken(take_pending(), None, load_rooms)
}

/// The daemon a jump targets: the link's own, else the local daemon's.
/// Never checked against the known daemons.
pub(super) fn jump_daemon(link: Option<String>, local: Option<String>) -> Option<String> {
    link.or(local)
}

/// Resolve a request already taken from the slot. The command takes
/// first and fetches the rooms only for a path, so a path that arrives
/// after the take is never resolved against a list fetched for nothing.
pub(super) fn resolve_taken(
    taken: Option<Pending>,
    local_daemon: Option<String>,
    load_rooms: impl FnOnce() -> Result<Vec<Room>, String>,
) -> Result<Option<OpenTarget>, String> {
    let path = match taken {
        None => return Ok(None),
        // A room link names ids, not a folder: nothing to load or match.
        Some(Pending::Room {
            room_id,
            harness_id,
            daemon_id,
        }) => {
            let daemon = jump_daemon(daemon_id, local_daemon);
            tracing::info!(room_id = %room_id, harness_id = ?harness_id, daemon = ?daemon, "open request: room jump");
            return Ok(Some(OpenTarget::Jump {
                room_id,
                harness_id,
                daemon,
            }));
        }
        Some(Pending::Path(path)) => path,
    };
    match load_rooms() {
        Ok(rooms) => {
            let target = resolve(&rooms, &path);
            tracing::info!(path = %path.display(), ?target, "open request resolved");
            Ok(Some(target))
        }
        Err(e) => {
            tracing::warn!(
                error = %e,
                path = %path.display(),
                "open request: loading rooms failed, restoring the pending path"
            );
            restore_pending(Pending::Path(path));
            Err(e)
        }
    }
}

/// Every stored room, archived and retired included, from the daemon over
/// the link (read-only `rooms list`, #800). A link that answers an error
/// (daemon not connected) is logged and returned, so the callers' own
/// failure handling runs.
pub(super) async fn fetch_rooms(set: &DaemonSet) -> Result<Vec<Room>, String> {
    // Always the local daemon: an open request names a folder on this machine.
    let link = set.link(None)?;
    let value = call_json(&link, Request::Rooms(RoomsRequest::List))
        .await
        .inspect_err(|e| tracing::warn!(error = %e, "open request: could not list the rooms"))?;
    serde_json::from_value(value).map_err(|e| {
        tracing::warn!(error = %e, "open request: the daemon's rooms did not parse");
        e.to_string()
    })
}

/// Resolve a link in this build's own scheme to the target
/// [`open_request_take`] would return, without the pending slot, the
/// window raise or the poke (#821). `None` for a link Skein does not
/// handle and for a focus link (the window is already in front).
pub(super) fn resolve_link(
    url: &str,
    schemes: &[String],
    local_daemon: Option<String>,
    load_rooms: impl FnOnce() -> Result<Vec<Room>, String>,
) -> Result<Option<OpenTarget>, String> {
    let action = Url::parse(url)
        .ok()
        .and_then(|parsed| link_action(&parsed, schemes));
    match action {
        None => {
            tracing::warn!(%url, "open request: ignoring a link Skein does not handle");
            Ok(None)
        }
        Some(LinkAction::Focus) => Ok(None),
        Some(LinkAction::Room {
            room_id,
            harness_id,
            daemon_id,
        }) => Ok(Some(OpenTarget::Jump {
            room_id,
            harness_id,
            daemon: jump_daemon(daemon_id, local_daemon),
        })),
        Some(LinkAction::Open(path)) => {
            let rooms = load_rooms()?;
            Ok(Some(resolve(&rooms, &path)))
        }
    }
}
