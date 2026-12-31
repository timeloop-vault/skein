//! The path scope of a remote connection (#982, docs/skeind-p3-design.md,
//! "Files and path scope"): pure and disk-only, so it can be tested without a
//! daemon. A remote origin may reach the workspace root and every stored
//! room's folder, and nothing else. [`gate`] applies it to a request.
//!
//! Every path is resolved by the OS before the comparison, so `..`, symlinks
//! and Windows junctions cannot step out. A path that does not exist yet (a
//! worktree about to be added, a file about to be written) resolves through
//! its deepest existing ancestor, which is canonicalized; the rest must be
//! plain names. A dangling link is refused, never read as a plain name.
//! The resolve -> use gap (TOCTOU) is accepted, as in `workspaces::browse`:
//! exploiting it needs write access inside the scope.
//!
//! On Windows:
//! - A requested path is screened as a string (`win_path::pre_disk`) before
//!   the disk is touched, because looking at a share path contacts its server.
//!   A share path passes only under a room folder or the root on that share;
//!   device paths, other `\\?\` forms, and a `\\?\` path that would mean
//!   something else without the prefix (`..`, `/` in a name) never pass. All
//!   are refused `outside_remote_scope`. [`RemoteScope::new`] resolves the
//!   stored room folders unscreened: the local user stored them.
//! - A requested path is then walked part by part (`win_path::screen_links`),
//!   and a link whose target would not pass that screen is refused before
//!   anything follows it: following one to a share contacts its server. So is
//!   a target in the NT namespace (`\Device\...`). A mounted volume counts
//!   as a folder. Each lookup uses the literal (`\\?\`) spelling.
//! - `workspaces.browse` claims its path, so it takes the same screen, and it
//!   screens a link in the listed folder before following it.
//! - Comparison ignores the `\\?\` prefix and ASCII case only
//!   (`workspaces::scope::is_under`).
//! - A not-yet-existing segment ending in `.` or a space, or holding a
//!   separator, is refused `not_found`: the name compared is not the name
//!   used.
//!
//! A room folder that resolves to a filesystem root (`/`, `C:\`, a UNC share
//! root) is not part of the scope: it would make the whole disk reachable.
//!
//! Refusals are bare codes: `not_absolute`, `no_workspace_root`,
//! `outside_workspace_root`, `outside_remote_scope`, `not_relative` (a review
//! path the review handlers' own `relative_key` does not accept, or that is
//! not the key they would use), `invalid_id` (an id that would become a file
//! name, see `claims::check_id`), `not_found` (a `..` in a path that does not
//! exist, or a missing/dangling target), `local_only`, and the io codes of
//! `workspaces::scope::io_code`. The one refusal with a sentence is
//! `trust_out_of_scope: <sentence>` (#1120): the folder a trust question
//! would cover is out of scope.

mod claims;
#[cfg(test)]
mod family_tests;
mod gate;
#[cfg(test)]
mod gate_tests;
#[cfg(test)]
mod id_tests;
#[cfg(test)]
mod link_support;
#[cfg(test)]
mod review_path_tests;
#[cfg(test)]
mod rooms_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust_tests;
#[cfg(all(test, windows))]
mod win_tests;

use std::path::{Component, Path, PathBuf};

use crate::db::Database;
use crate::review::{abs_path, relative_key};
use crate::win_path;
use crate::workspaces::scope::{canonical_absolute, io_code, is_under, screen_on_disk};

pub(super) use gate::gate;

/// Every code the gate can refuse with (the module docs), for the tests'
/// "passed the gate" checks.
#[cfg(test)]
const GATE_CODES: [&str; 11] = [
    "not_absolute",
    "no_workspace_root",
    "outside_workspace_root",
    "outside_remote_scope",
    "not_relative",
    "invalid_id",
    "not_found",
    "local_only",
    "unreadable",
    "permission_denied",
    "not_a_directory",
];

/// What a remote origin may reach: the workspace root and every stored room's
/// folder.
pub(crate) struct RemoteScope {
    root: Option<PathBuf>,
    rooms: Vec<PathBuf>,
    /// The share paths a Windows request may look at: under the root or a room
    /// folder, as resolved or as stored.
    screen: Vec<win_path::Key>,
}

fn win_key(path: &Path) -> Option<win_path::Key> {
    path.to_str().and_then(win_path::key)
}

impl RemoteScope {
    /// `root` is the canonical workspace root; `room_cwds` as stored. A cwd
    /// is resolved like a request path, so a folder that is gone (an archived
    /// room whose worktree was removed) still counts. One that is not
    /// absolute, or cannot be resolved, is skipped: it is never resolved
    /// against the daemon's own cwd. One that resolves to a filesystem root
    /// is skipped too: it would widen the scope to the whole disk.
    pub(crate) fn new(root: Option<&Path>, room_cwds: &[String]) -> Self {
        let mut rooms = Vec::new();
        let mut screen: Vec<_> = root.and_then(win_key).into_iter().collect();
        for cwd in room_cwds {
            let Ok(folder) = resolve(cwd) else { continue };
            let bare_root = cfg!(windows) && win_key(&folder).is_some_and(|k| k.is_root());
            if folder.file_name().is_none() || bare_root {
                continue;
            }
            screen.extend(win_key(&folder));
            screen.extend(win_path::key(cwd));
            rooms.push(folder);
        }
        Self {
            root: root.map(Path::to_path_buf),
            rooms,
            screen,
        }
    }

    /// [`screen_on_disk`] with this scope's share paths.
    fn screen(&self, path: &str) -> Result<(), String> {
        Ok(screen_on_disk(path, &self.screen)?)
    }

    /// The scope as stored now: `root` and every stored room's folder.
    ///
    /// # Errors
    /// The database's message. Fail closed: no room list, no scope.
    pub(crate) fn load(db: &Database, root: Option<&Path>) -> Result<Self, String> {
        Ok(Self::new(root, &db.room_cwds()?))
    }

    /// Rule 1: `path` must resolve under a room folder or the root.
    ///
    /// # Errors
    /// A refusal code, see the module docs.
    pub(crate) fn check_scoped(&self, path: &str) -> Result<PathBuf, String> {
        self.screen(path)?;
        let resolved = resolve(path)?;
        let under_room = self.rooms.iter().any(|r| is_under(&resolved, r));
        let under_ws = self.root.as_ref().is_some_and(|r| is_under(&resolved, r));
        if under_room || under_ws {
            Ok(resolved)
        } else if self.root.is_none() {
            Err("no_workspace_root".into())
        } else {
            Err("outside_remote_scope".into())
        }
    }

    /// Rule 1 for a review file of the room folder `cwd`, named exactly as the
    /// review handlers name it: `relative_key(cwd, path)` (which turns `\`
    /// into `/` and refuses anything outside the worktree or with a `.`/`..`
    /// segment), then `abs_path(cwd, key)`. The handlers that fall back to a
    /// plain `norm(path)` when there is no key are refused here instead, so
    /// the fallback is never reached. With `exact` (accept and reject, which
    /// hand `path` itself to `abs_path`) the key must equal `path`.
    ///
    /// # Errors
    /// `not_relative`, or as [`Self::check_scoped`].
    pub(crate) fn check_review(
        &self,
        cwd: &str,
        path: &str,
        exact: bool,
    ) -> Result<PathBuf, String> {
        let key = relative_key(cwd, path).ok_or("not_relative")?;
        if exact && key != path {
            return Err("not_relative".into());
        }
        self.check_scoped(&abs_path(cwd, &key).to_string_lossy())
    }

    /// Rule 2: `path` must resolve under the workspace root (rooms do not
    /// count).
    ///
    /// # Errors
    /// `no_workspace_root` without a root, `outside_workspace_root`, or as
    /// [`Self::check_scoped`].
    pub(crate) fn check_root(&self, path: &str) -> Result<PathBuf, String> {
        let root = self.root.as_deref().ok_or("no_workspace_root")?;
        self.screen(path)?;
        let resolved = resolve(path)?;
        if is_under(&resolved, root) {
            Ok(resolved)
        } else {
            Err("outside_workspace_root".into())
        }
    }
}

/// Windows only: would Win32 read this name as another once it sits in a plain
/// path? It trims a trailing `.` or space, and splits at a `/` that a `\\?\`
/// path holds inside one name. Never true elsewhere.
fn win32_rereads(name: &std::ffi::OsStr) -> bool {
    cfg!(windows) && {
        let s = name.to_string_lossy();
        s.ends_with('.') || s.ends_with(' ') || s.contains(['/', '\\'])
    }
}

/// The canonical form of an absolute path, existing or not.
fn resolve(path: &str) -> Result<PathBuf, String> {
    let requested = Path::new(path);
    if !requested.is_absolute() {
        return Err("not_absolute".into());
    }
    // `symlink_metadata` does not follow a link, so a dangling one counts as
    // existing and then fails to canonicalize: refused, not read as a name.
    match std::fs::symlink_metadata(requested) {
        Ok(_) => return canonical_absolute(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_code(e.kind()).into()),
    }
    // Lexical `..` on a path that does not exist cannot be told apart from an
    // escape once a link sits in the middle.
    if requested
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("not_found".into());
    }
    for ancestor in requested.ancestors().skip(1) {
        match std::fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let mut resolved = canonical_absolute(&ancestor.to_string_lossy())?;
                let tail = requested
                    .strip_prefix(ancestor)
                    .map_err(|_| "unreadable".to_owned())?;
                for component in tail.components() {
                    match component {
                        Component::Normal(name) => {
                            if win32_rereads(name) {
                                return Err("not_found".into());
                            }
                            resolved.push(name);
                        }
                        _ => return Err("not_found".into()),
                    }
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_code(e.kind()).into()),
        }
    }
    Err("not_found".into())
}
