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
//! On Windows a not-yet-existing segment ending in `.` or a space is refused
//! `not_found`: Win32 trims it, so the name compared is not the name used.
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

use std::path::{Component, Path, PathBuf};

use crate::db::Database;
use crate::review::{abs_path, relative_key};
use crate::workspaces::scope::{canonical_absolute, io_code};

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
}

impl RemoteScope {
    /// `root` is the canonical workspace root; `room_cwds` as stored. A cwd
    /// is resolved like a request path, so a folder that is gone (an archived
    /// room whose worktree was removed) still counts. One that is not
    /// absolute, or cannot be resolved, is skipped: it is never resolved
    /// against the daemon's own cwd. One that resolves to a filesystem root
    /// is skipped too: it would widen the scope to the whole disk.
    pub(crate) fn new(root: Option<&Path>, room_cwds: &[String]) -> Self {
        Self {
            root: root.map(Path::to_path_buf),
            rooms: room_cwds
                .iter()
                .filter_map(|c| resolve(c).ok())
                .filter(|p| p.file_name().is_some())
                .collect(),
        }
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
        let resolved = resolve(path)?;
        let under_room = self.rooms.iter().any(|r| resolved.starts_with(r));
        let under_ws = self.root.as_ref().is_some_and(|r| resolved.starts_with(r));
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
        let resolved = resolve(path)?;
        if resolved.starts_with(root) {
            Ok(resolved)
        } else {
            Err("outside_workspace_root".into())
        }
    }
}

/// Windows only: Win32 trims a trailing `.` or space from a name, so a name
/// that has one is not the name that would be used. Never true elsewhere.
fn win32_trims(name: &std::ffi::OsStr) -> bool {
    cfg!(windows) && {
        let s = name.to_string_lossy();
        s.ends_with('.') || s.ends_with(' ')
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
                            if win32_trims(name) {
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
