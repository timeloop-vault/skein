//! The two gate actions a client can ask for (#842): look at a room's folder
//! again, and the reviewer's "it's the same repo". Both read the disk and git
//! outside the store lock and write through one field-level room edit.

use std::path::Path;

use skein_proto::rooms::{RepoIdentity, Room, RoomGate};

use super::{FolderState, GATE_ORIGIN, apply_verdict, evaluate_room, folder_state};
use crate::git::{repo_identity_impl, repo_root_for_path};
use crate::room_store::RoomStore;

/// The room's current record.
fn find_room(store: &RoomStore, room_id: &str) -> Result<Room, String> {
    let rooms = store
        .rooms_if_loaded()
        .ok_or_else(|| "rooms store not ready: no rooms load has succeeded yet".to_owned())?;
    rooms
        .into_iter()
        .find(|r| r.id == room_id)
        .ok_or_else(|| "unknown_room".to_owned())
}

fn gate_of(store: &RoomStore, room_id: &str) -> Result<Option<RoomGate>, String> {
    find_room(store, room_id).map(|r| r.gate)
}

/// Look at the room's folder now and store the verdict. Returns the room's
/// resulting gate.
///
/// # Errors
/// `unknown_room`, or the store refused the write.
pub fn recheck_gate(store: &RoomStore, room_id: &str) -> Result<Option<RoomGate>, String> {
    let room = find_room(store, room_id)?;
    apply_verdict(store, &evaluate_room(&room))?;
    gate_of(store, room_id)
}

/// The identity worth storing for the repo at `cwd`.
fn storable_identity(cwd: &str) -> Result<RepoIdentity, String> {
    match repo_identity_impl(cwd) {
        Ok(Some(dto)) if !dto.shallow && !dto.root_commits.is_empty() => Ok(RepoIdentity {
            root_commits: dto.root_commits,
            origin_url: dto.origin_url.filter(|u| !u.is_empty()),
        }),
        Ok(_) => Err("not_storable".to_owned()),
        Err(e) => {
            tracing::warn!(error = %e, "room gate: reading the repository identity failed");
            Err("not_storable".to_owned())
        }
    }
}

/// The reviewer's "it's the same repo": the folder's identity becomes the
/// room's, the gate is cleared and `repoRoot` is re-derived (never cleared),
/// in one edit. Returns the room's resulting gate.
///
/// # Errors
/// `unknown_room`; `folder_missing` (no such folder); `not_storable` (not a
/// repo, no commits, or shallow). Nothing changes on a refusal.
pub fn confirm_same_repo(store: &RoomStore, room_id: &str) -> Result<Option<RoomGate>, String> {
    let room = find_room(store, room_id)?;
    let cwd = room.cwd.clone().ok_or("folder_missing")?;
    let path = Path::new(&cwd);
    if folder_state(path) == FolderState::Missing {
        return Err("folder_missing".to_owned());
    }
    let identity = storable_identity(&cwd)?;
    let derived_root = repo_root_for_path(path);
    store.edit_room(GATE_ORIGIN, room_id, |r| {
        // A repoint that raced this look is not confirmed.
        if r.cwd.as_deref() != Some(cwd.as_str()) {
            return;
        }
        r.repo_identity = Some(identity);
        r.gate = None;
        if let Some(root) = derived_root {
            r.repo_root = Some(root);
        }
    })?;
    gate_of(store, room_id)
}
