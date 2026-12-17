//! Resolution: which room, if any, a requested folder means.

use std::cmp::Reverse;
use std::path::Path;

use serde::Serialize;

use crate::db::Room;
use crate::git::{IdentityCheck, check_identity};
use crate::room_paths::{normalize_path_for_match, path_match_kind, strip_verbatim};

/// What the frontend should do with a taken request.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum OpenTarget {
    /// Rooms whose folder is, or contains, the requested one — all
    /// equally good, best first. Open rooms beat archived ones, so the
    /// list is either all open (the frontend keeps you in the room you
    /// are already in if it is one of them) or all archived (most
    /// recently archived first, to be reopened). `folder` is what to
    /// seed New room with if none of them is still around.
    Room {
        room_ids: Vec<String>,
        archived: bool,
        folder: String,
    },
    /// No room owns the folder: open New room seeded with it.
    NewRoom { folder: String },
    /// The path does not exist (or cannot be read).
    Missing { path: String },
    /// A room link (`<scheme>://room/<roomId>?daemon=<daemonId>`): the ids
    /// exactly as the link carried them. `daemon` is the link's, else the
    /// local daemon's id (`None` before its first hello). Not checked
    /// against the stored rooms or the known daemons here - the frontend
    /// resolves them, and handles ids that no longer exist.
    Jump {
        room_id: String,
        harness_id: Option<String>,
        daemon: Option<String>,
    },
}

/// A room as the matcher sees it: its folder, canonicalized where it
/// still exists, then normalized.
pub(super) struct Candidate<'a> {
    pub(super) room: &'a Room,
    pub(super) cwd_norm: String,
}

/// Every room tied for best owner of `query_norm`. Deepest folder wins
/// (rooms can nest); at that folder open rooms beat archived ones; and
/// archived ones rank most recently archived first. A room whose folder
/// sits *under* the query is no owner at all — `skein ~/code` must not
/// jump into one of the dozens of rooms below it.
pub(super) fn best_rooms<'a>(query_norm: &str, candidates: &[Candidate<'a>]) -> Vec<&'a Room> {
    let owners: Vec<&Candidate<'a>> = candidates
        .iter()
        // A retired room (#417) is history and owns nothing.
        .filter(|c| c.room.retired.is_none())
        .filter(|c| {
            matches!(
                path_match_kind(query_norm, &c.cwd_norm),
                Some("cwd" | "inside_room")
            )
        })
        // A folder that now holds a different repo than the room was made
        // in (#418) is not that room's folder any more. Checked after the
        // path filter: it opens repos, so only pay for path matches.
        .filter(|c| {
            let cwd = c.room.cwd.as_deref().unwrap_or_default();
            check_identity(c.room.repo_identity.as_ref(), Path::new(cwd)) != IdentityCheck::Mismatch
        })
        .collect();
    let Some(deepest) = owners.iter().map(|c| c.cwd_norm.len()).max() else {
        return Vec::new();
    };
    let at_deepest = owners.into_iter().filter(|c| c.cwd_norm.len() == deepest);
    let (open, mut archived): (Vec<_>, Vec<_>) = at_deepest
        .map(|c| c.room)
        .partition(|r| r.archived.is_none());
    if !open.is_empty() {
        return open;
    }
    archived.sort_by_key(|r| Reverse(r.archived));
    archived
}

/// Canonicalize and render as a string a caller can use — the frontend
/// seeds New room with this, so it must never carry a Windows verbatim
/// (`\\?\`) prefix (#393): `dunce::canonicalize` avoids that prefix for an
/// ordinary path, but still emits it for a UNC path, one over 260
/// characters, or one hitting a reserved name.
pub(super) fn canonical_string(path: &Path) -> Option<String> {
    dunce::canonicalize(path)
        .ok()
        .map(|p| strip_verbatim(&p.to_string_lossy()).into_owned())
}

/// Resolve `requested` against `rooms`. Touches the disk — canonicalize
/// per room, and a repo walk when nothing matches — so callers run it
/// off the main thread.
pub(crate) fn resolve(rooms: &[Room], requested: &Path) -> OpenTarget {
    let Ok(canon) = dunce::canonicalize(requested) else {
        return OpenTarget::Missing {
            path: requested.to_string_lossy().into_owned(),
        };
    };
    // A file opens the folder it sits in. Opening the file itself in
    // the room's `files` harness (#185) is a later slice of #255.
    let folder = if canon.is_dir() {
        canon
    } else {
        canon
            .parent()
            .map_or_else(|| canon.clone(), Path::to_path_buf)
    };
    // Stripped before it ever leaves this function: `folder_str` reaches
    // the frontend both directly (`Room.folder`) and via `canonical_string`
    // below, and New room must never be seeded with a verbatim path (#393).
    let folder_str = strip_verbatim(&folder.to_string_lossy()).into_owned();
    let query = normalize_path_for_match(&folder_str);

    let candidates: Vec<Candidate> = rooms
        .iter()
        .filter_map(|room| {
            let cwd = room.cwd.as_deref().filter(|c| !c.is_empty())?;
            // A folder that no longer exists keeps its stored spelling:
            // it cannot contain anything that does exist anyway.
            let cwd = canonical_string(Path::new(cwd)).unwrap_or_else(|| cwd.to_owned());
            Some(Candidate {
                room,
                cwd_norm: normalize_path_for_match(&cwd),
            })
        })
        .collect();

    let best = best_rooms(&query, &candidates);
    if let Some(first) = best.first() {
        return OpenTarget::Room {
            archived: first.archived.is_some(),
            room_ids: best.iter().map(|r| r.id.clone()).collect(),
            folder: folder_str,
        };
    }

    // Seed New room with the checkout the folder is in, not the folder
    // itself: a shell is usually somewhere deep inside a repo, and the
    // dialog only recognises a repo at its root. It then resolves a
    // linked worktree to its main checkout on its own, as it would for
    // a folder picked by hand.
    let seed = skein_git::Repo::enclosing_workdir(&folder)
        .and_then(|w| canonical_string(&w))
        .unwrap_or(folder_str);
    OpenTarget::NewRoom { folder: seed }
}
