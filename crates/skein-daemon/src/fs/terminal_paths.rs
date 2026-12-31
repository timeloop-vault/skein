//! File paths printed in a harness terminal (#991), resolved on the host the
//! room lives on. The client proposes every stretch of a line that might be a
//! path; this side keeps the ones that exist AND lie inside a stored room's
//! folder, so the request is no existence oracle for the rest of the disk.
//!
//! A remote client can send any string, and an absolute one replaces `cwd`.
//! So a candidate is first checked LEXICALLY (no disk, no network) against the
//! room folders; an out-of-room candidate is never touched on disk (no stat,
//! no canonicalize: a UNC or device path would make the host reach out). Only
//! a candidate that passes goes on to the canonical check, which still stops
//! a symlink or junction inside a room that points outside. On Windows the
//! candidate is screened for links to a share or device before that
//! (`screen_on_disk`), since following one contacts its server.

use std::path::{Component, Path, PathBuf, Prefix};

use crate::db::Database;
use crate::win_path;
use crate::workspaces::scope::screen_on_disk;

use super::ensure_room_scope;

/// The most candidates answered; later ones come back `null`, so the reply
/// keeps the request's length and order.
const MAX_CANDIDATES: usize = 64;

/// `fs.resolvePaths`: for each candidate, the absolute path it names when it
/// exists and its canonical form sits inside a room's folder, else `None`.
/// Relative candidates resolve against `cwd`, `~/...` against the home
/// directory. `cwd` itself must be in scope (an error, like the other fs
/// requests); a candidate outside every room is `None`, never an error.
///
/// The path is returned as resolved (not canonicalized): on Windows the
/// canonical form is a `\\?\` path some handlers refuse.
pub fn resolve_paths_impl(
    cwd: &str,
    candidates: &[String],
    db: &Database,
) -> Result<Vec<Option<String>>, String> {
    ensure_room_scope(db, cwd)?;
    let roots = Roots::from_cwds(&db.room_cwds()?);
    let home = skein_harness::home_dir();
    Ok(candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if i >= MAX_CANDIDATES {
                return None;
            }
            let path = roots.resolve(Path::new(cwd), home.as_deref(), c)?;
            path.into_os_string().into_string().ok()
        })
        .collect())
}

/// The room folders, computed once per request. A room whose folder is a
/// filesystem root (stored or canonical spelling) contributes nothing, as in
/// the remote scope (#982): it would put the whole disk in scope.
struct Roots {
    /// Each cwd as stored and as canonical, for the lexical gate.
    lexical: Vec<PathBuf>,
    /// Canonical cwds only; a cwd that does not canonicalize is skipped, as
    /// `ensure_room_scope` does.
    canonical: Vec<PathBuf>,
    /// The share paths a candidate may go through (Windows link screen).
    screen: Vec<win_path::Key>,
}

impl Roots {
    fn from_cwds(cwds: &[String]) -> Self {
        let mut lexical = Vec::new();
        let mut canonical = Vec::new();
        for cwd in cwds {
            let stored = PathBuf::from(cwd);
            if is_filesystem_root(&stored) {
                continue;
            }
            let canon = std::fs::canonicalize(cwd).ok();
            if canon.as_deref().is_some_and(is_filesystem_root) {
                continue;
            }
            lexical.push(stored);
            if let Some(canon) = canon {
                lexical.push(canon.clone());
                canonical.push(canon);
            }
        }
        let screen = lexical
            .iter()
            .filter_map(|r| r.to_str().and_then(win_path::key))
            .collect();
        Self {
            lexical,
            canonical,
            screen,
        }
    }

    /// The candidate's path when it is lexically inside a room, exists, and
    /// its canonical form (symlinks followed) is still inside a room.
    fn resolve(&self, cwd: &Path, home: Option<&Path>, candidate: &str) -> Option<PathBuf> {
        let path = match candidate
            .strip_prefix("~/")
            .or_else(|| candidate.strip_prefix("~\\"))
        {
            Some(rest) => home?.join(rest),
            // `join` with an absolute candidate replaces `cwd` outright.
            None => cwd.join(candidate),
        };
        if !path.is_absolute() || !lexically_in_roots(&path, &self.lexical) {
            return None;
        }
        screen_on_disk(path.to_str()?, &self.screen).ok()?;
        // Fails for a path that does not exist, so it doubles as the check.
        let canon = std::fs::canonicalize(&path).ok()?;
        self.canonical
            .iter()
            .any(|root| canon.starts_with(root))
            .then_some(path)
    }
}

/// Pure, no disk: is `path` (absolute) under any of `roots` once both are
/// normalized (`.` dropped, `..` resolved against the preceding name, a `..`
/// above the root refused, `\\?\C:\` read as `C:\`; compared per component,
/// case-insensitively on Windows)? A root that cannot be normalized is skipped.
fn lexically_in_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(path) = normalize(path) else {
        return false;
    };
    roots
        .iter()
        .filter_map(|r| normalize(r))
        .any(|root| !root.is_empty() && path.starts_with(&root))
}

/// The path as comparison keys: prefix and root first, then the names.
fn normalize(path: &Path) -> Option<Vec<String>> {
    normalize_parts(path).map(|(keys, _)| keys)
}

/// True when `path` normalizes to nothing but its prefix and root (`/`, `C:\`,
/// `\\?\C:\`, a bare UNC share root), or cannot be normalized at all.
fn is_filesystem_root(path: &Path) -> bool {
    normalize_parts(path).is_none_or(|(keys, anchors)| keys.len() <= anchors)
}

/// The normalized keys and how many of them are the prefix and root anchors.
fn normalize_parts(path: &Path) -> Option<(Vec<String>, usize)> {
    let mut keys: Vec<String> = Vec::new();
    let mut anchors = 0;
    for c in path.components() {
        match c {
            Component::Prefix(p) => {
                keys.push(match p.kind() {
                    Prefix::VerbatimDisk(d) | Prefix::Disk(d) => {
                        format!("{}:", char::from(d.to_ascii_uppercase()))
                    }
                    Prefix::VerbatimUNC(server, share) | Prefix::UNC(server, share) => {
                        format!(
                            "\\\\{}\\{}",
                            server.to_string_lossy(),
                            share.to_string_lossy()
                        )
                    }
                    _ => p.as_os_str().to_string_lossy().into_owned(),
                });
                anchors += 1;
            }
            Component::RootDir => {
                keys.push(String::from("\\"));
                anchors += 1;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if keys.len() <= anchors {
                    return None;
                }
                keys.pop();
            }
            Component::Normal(n) => keys.push(n.to_string_lossy().into_owned()),
        }
    }
    if cfg!(windows) {
        for k in &mut keys {
            *k = k.to_lowercase();
        }
    }
    Some((keys, anchors))
}

/// `fs.pathInRoom`: `Some(rel)` when `path` is an existing regular file inside
/// `root` (`rel` is `/`-joined), else `None`. `root` must be in scope.
pub fn path_in_room_impl(root: &str, path: &str, db: &Database) -> Result<Option<String>, String> {
    ensure_room_scope(db, root)?;
    Ok(file_rel_in_root(Path::new(root), Path::new(path)))
}

/// Both sides are canonicalized, so symlinks, case and `\\?\` prefixes
/// compare equal; anything unreadable or missing is `None`.
fn file_rel_in_root(root: &Path, path: &Path) -> Option<String> {
    let root = std::fs::canonicalize(root).ok()?;
    let path = std::fs::canonicalize(path).ok()?;
    if !std::fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let rel = path.strip_prefix(&root).ok()?;
    let parts: Vec<&str> = rel
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    if parts.is_empty() || parts.len() != rel.components().count() {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests;
