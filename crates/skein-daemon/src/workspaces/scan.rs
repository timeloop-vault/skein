//! The `list` scan: main checkouts under the root.

use std::fs;
use std::path::Path;

use skein_proto::workspaces::WorkspaceEntry;

use super::{is_hidden_or_ignored, path_string};

/// Whether `dir` is a main checkout: its `.git` is itself a directory. A
/// worktree's `.git` is a file; a symlinked `.git` does not count.
fn is_checkout(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(".git")).is_ok_and(|m| m.file_type().is_dir())
}

struct Scan {
    max_depth: usize,
    cap: usize,
    entries: Vec<WorkspaceEntry>,
    truncated: bool,
}

impl Scan {
    fn visit(&mut self, dir: &Path, depth: usize) {
        if self.truncated {
            return;
        }
        if is_checkout(dir) {
            if self.entries.len() >= self.cap {
                self.truncated = true;
                return;
            }
            self.entries.push(entry(dir));
            return;
        }
        if depth >= self.max_depth {
            return;
        }
        let Ok(read) = fs::read_dir(dir) else { return };
        let mut children: Vec<_> = read
            .filter_map(Result::ok)
            // `DirEntry::file_type` does not follow a symlink: a symlinked
            // directory is neither a dir here nor scanned.
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| !is_hidden_or_ignored(&e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .collect();
        children.sort();
        for child in children {
            self.visit(&child, depth + 1);
        }
    }
}

fn entry(dir: &Path) -> WorkspaceEntry {
    let head_branch = skein_git::Repo::open(dir)
        .ok()
        .and_then(|r| r.head_branch());
    WorkspaceEntry {
        path: path_string(dir),
        name: dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        head_branch,
    }
}

/// The checkouts under `root` down to `max_depth`, sorted by path, and whether
/// the `cap` cut the scan short.
pub(super) fn scan(root: &Path, max_depth: usize, cap: usize) -> (Vec<WorkspaceEntry>, bool) {
    let mut s = Scan {
        max_depth,
        cap,
        entries: Vec::new(),
        truncated: false,
    };
    s.visit(root, 0);
    s.entries.sort_by(|a, b| a.path.cmp(&b.path));
    (s.entries, s.truncated)
}
