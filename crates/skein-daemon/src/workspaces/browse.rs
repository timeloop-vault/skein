//! The `browse` listing: sub-directories of a folder inside the root.

use std::fs;
use std::path::Path;

use skein_proto::workspaces::{BrowseEntry, WorkspaceBrowse};

use super::scope::{is_under, screen_on_disk};
use super::{is_hidden_or_ignored, path_string};
use crate::win_path;

/// Hidden and build-output directories are filtered from listings only: one
/// named explicitly under the root (say `<root>/node_modules`) can still be
/// browsed, because it is inside the root.
pub(super) fn browse(root: &Path, path: &str) -> Result<WorkspaceBrowse, String> {
    // Canonical first, so `..` and symlinks are resolved before the check.
    // The canonicalize -> is_under -> read_dir gap (TOCTOU) is accepted:
    // exploiting it needs write access inside the root.
    let canonical = super::scope::canonical_absolute(path)?;
    // Component-wise: `/ws-evil` is not under `/ws`.
    if !is_under(&canonical, root) {
        return Err("outside_workspace_root".into());
    }
    if !canonical.is_dir() {
        return Err("not_a_directory".into());
    }
    let read = fs::read_dir(&canonical).map_err(|_| "not_found".to_owned())?;
    let screen: Vec<_> = root.to_str().and_then(win_path::key).into_iter().collect();
    let mut entries: Vec<BrowseEntry> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if is_hidden_or_ignored(&name) {
                return None;
            }
            let file_type = e.file_type().ok()?;
            let full = if file_type.is_symlink() {
                // A link counts only when its target is a directory inside
                // the root. On Windows, one that leads to a share elsewhere
                // is left out before anything follows it.
                screen_on_disk(e.path().to_str()?, &screen).ok()?;
                let target = dunce::canonicalize(e.path()).ok()?;
                if !(target.is_dir() && is_under(&target, root)) {
                    return None;
                }
                e.path()
            } else if file_type.is_dir() {
                e.path()
            } else {
                return None;
            };
            Some(BrowseEntry {
                name,
                path: path_string(&full),
            })
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(WorkspaceBrowse {
        path: path_string(&canonical),
        entries,
    })
}
