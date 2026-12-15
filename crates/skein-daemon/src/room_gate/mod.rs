//! The daemon's verdict on a room's folder (#842): is it there, and is it
//! still the repository the room was made for (#164, #418)?
//!
//! [`evaluate_room`] looks at the disk and returns the verdict plus the repo
//! metadata to backfill; it takes no lock and touches no store, so a test
//! can call it with a room and a tempdir. [`apply_verdicts`] writes the
//! results as a field-level room edit (`RoomStore::edit_room(s)`): nothing is
//! written or broadcast when nothing changed. The rules are the app's
//! (`repoIdentity.ts`: `compareIdentity`, `repoMetaFields`):
//!
//! - a missing folder gates an open room and leaves identity and `repoRoot`
//!   alone (`repoRoot` is never cleared, #164);
//! - a different repository gates an open room and leaves them alone too;
//! - otherwise the room is not gated, `repoRoot` is re-derived when the
//!   folder yields one (a room that already has one only takes the new value
//!   when the identity check says the same repo), and a room with no stored
//!   identity gets one when the folder is a non-shallow repo with a root
//!   commit. A shallow clone is unknown: never stored, never flagged.
//!
//! An archived room is never gated (its stored gate is cleared) but gets the
//! backfill. The gate is only a record of the last look: the spawn's own
//! checks (`SpawnPlan::from_record`) stay the enforcement, and a refused
//! spawn writes the verdict through [`note_refusal`].

use std::io::ErrorKind;
use std::path::Path;

use skein_proto::rooms::{RepoIdentity, Room, RoomGate};

use crate::git::{IdentityCheck, check_identity, repo_identity_impl, repo_root_for_path};
use crate::room_store::RoomStore;

mod actions;
#[cfg(test)]
mod tests;

pub use actions::{confirm_same_repo, recheck_gate};

/// The origin of every `rooms-changed` event this module causes.
pub const GATE_ORIGIN: &str = "daemon-gate";

/// What one look at a room's folder found. Carries the `cwd` and archived
/// state it looked at, so a write that raced a repoint or an archive is
/// dropped rather than applied to a room it was not about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomVerdict {
    pub room_id: String,
    pub cwd: Option<String>,
    pub archived: bool,
    /// The room's stored `repoIdentity` the look was made against; a write
    /// to a room whose identity has since changed is dropped.
    pub stored_identity: Option<RepoIdentity>,
    /// The gate the room should now hold (`None` = not gated).
    pub gate: Option<RoomGate>,
    /// A new `repoRoot` to store; `None` = leave it as it is.
    pub repo_root: Option<String>,
    /// An identity to store for a room that has none; `None` = leave it.
    pub repo_identity: Option<RepoIdentity>,
    /// The look could not tell (a filesystem error that is not "missing"):
    /// the room keeps whatever gate it holds.
    pub keep_gate: bool,
}

/// What the file system says about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderState {
    /// A directory.
    Present,
    /// Not there, or there but not a directory.
    Missing,
    /// The metadata call failed some other way (permissions, a flaky
    /// network share): neither a gate nor a refusal may be derived from it.
    Unknown,
}

/// The one folder test the room gate and the spawn share, so they cannot
/// disagree.
#[must_use]
pub fn folder_state(path: &Path) -> FolderState {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => FolderState::Present,
        Ok(_) => FolderState::Missing,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            FolderState::Missing
        }
        Err(e) => {
            tracing::debug!(path = %path.display(), error = %e, "room gate: folder state unknown");
            FolderState::Unknown
        }
    }
}

/// Look at `room`'s folder on the disk. Blocking git and file work: call it
/// outside every lock.
#[must_use]
pub fn evaluate_room(room: &Room) -> RoomVerdict {
    let archived = room.archived.is_some();
    let mut verdict = RoomVerdict {
        room_id: room.id.clone(),
        cwd: room.cwd.clone(),
        archived,
        stored_identity: room.repo_identity.clone(),
        gate: None,
        repo_root: None,
        repo_identity: None,
        keep_gate: false,
    };
    let Some(cwd) = room.cwd.as_deref() else {
        return verdict;
    };
    let path = Path::new(cwd);
    match folder_state(path) {
        FolderState::Present => {}
        FolderState::Missing => {
            verdict.gate = (!archived).then_some(RoomGate::MissingFolder);
            return verdict;
        }
        FolderState::Unknown => {
            verdict.keep_gate = true;
            return verdict;
        }
    }
    let check = check_identity(room.repo_identity.as_ref(), path);
    if check == IdentityCheck::Mismatch {
        verdict.gate = (!archived).then_some(RoomGate::RepoMismatch);
        return verdict;
    }
    verdict.repo_root = next_repo_root(room.repo_root.as_deref(), repo_root_for_path(path), check)
        .filter(|root| room.repo_root.as_deref() != Some(root.as_str()));
    if room.repo_identity.is_none() {
        verdict.repo_identity = probe_identity(cwd);
    }
    verdict
}

/// Only a verified-same repo may change an existing `repoRoot`; a room with
/// none takes the derived one; nothing derived keeps the current (never
/// clears).
fn next_repo_root(
    current: Option<&str>,
    derived: Option<String>,
    check: IdentityCheck,
) -> Option<String> {
    match (current, derived) {
        (_, None) => current.map(str::to_owned),
        (None, Some(derived)) => Some(derived),
        (Some(current), Some(derived)) => Some(if check == IdentityCheck::Same {
            derived
        } else {
            current.to_owned()
        }),
    }
}

/// The identity worth storing for the repo at `cwd`: not shallow, with at
/// least one root commit.
fn probe_identity(cwd: &str) -> Option<RepoIdentity> {
    match repo_identity_impl(cwd) {
        Ok(Some(dto)) if !dto.shallow && !dto.root_commits.is_empty() => Some(RepoIdentity {
            root_commits: dto.root_commits,
            origin_url: dto.origin_url.filter(|u| !u.is_empty()),
        }),
        Ok(_) => None,
        Err(e) => {
            tracing::warn!(error = %e, "room gate: reading the repository identity failed");
            None
        }
    }
}

/// Write one verdict into the room, if it is still about this room.
fn apply_to(room: &mut Room, v: &RoomVerdict) {
    if room.id != v.room_id
        || room.cwd != v.cwd
        || room.archived.is_some() != v.archived
        || room.repo_identity != v.stored_identity
    {
        return;
    }
    if !v.keep_gate {
        room.gate = v.gate;
    }
    if let Some(root) = &v.repo_root {
        room.repo_root = Some(root.clone());
    }
    if room.repo_identity.is_none()
        && let Some(identity) = &v.repo_identity
    {
        room.repo_identity = Some(identity.clone());
    }
}

/// Store one verdict (field-level, origin [`GATE_ORIGIN`]). `Ok(true)` when
/// the room changed; nothing is written or broadcast otherwise.
///
/// # Errors
/// The store refused the write (not loaded yet, or the write failed).
pub fn apply_verdict(store: &RoomStore, verdict: &RoomVerdict) -> Result<bool, String> {
    store.edit_room(GATE_ORIGIN, &verdict.room_id, |room| {
        apply_to(room, verdict);
    })
}

/// Store many verdicts in one batch: one revision bump and one event per
/// changed room. Returns the number of rooms that changed.
///
/// # Errors
/// As [`apply_verdict`].
pub fn apply_verdicts(store: &RoomStore, verdicts: &[RoomVerdict]) -> Result<usize, String> {
    let by_id: std::collections::HashMap<&str, &RoomVerdict> =
        verdicts.iter().map(|v| (v.room_id.as_str(), v)).collect();
    store.edit_rooms(GATE_ORIGIN, |room| {
        if let Some(v) = by_id.get(room.id.as_str()) {
            apply_to(room, v);
        }
    })
}

/// A spawn was refused for the folder: record the matching gate, so the
/// verdict is right even if the folder changed after the load. Never gates an
/// archived room. Failures are logged only.
///
/// `judged` is the stored identity of the room record the refusal was decided
/// against; when the stored one has changed since (a confirm, a repoint), the
/// refusal is stale and sets no gate.
pub fn note_refusal(
    store: &RoomStore,
    room_id: &str,
    gate: RoomGate,
    judged: Option<&RepoIdentity>,
) {
    let result = store.edit_room(GATE_ORIGIN, room_id, |room| {
        // `evaluate_room` never gates a room with no folder: neither may a refusal.
        if room.archived.is_none() && room.cwd.is_some() && room.repo_identity.as_ref() == judged {
            room.gate = Some(gate);
        }
    });
    if let Err(e) = result {
        tracing::warn!(room = room_id, error = %e, "room gate: recording a refusal failed");
    }
}
