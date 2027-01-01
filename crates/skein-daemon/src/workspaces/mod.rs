//! The daemon's optional workspace root (#981): where the checkouts live on
//! the machine skeind runs on, so a remote client can pick a folder without
//! typing a path (docs/skeind-p3-design.md, "Workspaces and the folder
//! browser").
//!
//! The root is configured at start (`--workspace-root` /
//! `SKEIND_WORKSPACE_ROOT`) and can be changed while running (the accept setting);
//! it is canonicalized before it is set. Clones share one root. `list` scans it for
//! main checkouts; `browse` lists the sub-directories of a folder that is the
//! root or under it. Both only read.
//!
//! Depth convention: the root is depth 0 and counts if it is itself a checkout;
//! its children are depth 1, and checkouts are looked for down to depth
//! [`SCAN_DEPTH`] (3). A checkout is a directory whose `.git` is a directory
//! (a worktree's `.git` is a file, so it is not listed); the scan does not
//! descend into one.
//!
//! Errors are bare refusal codes, like the room gate's: `no_workspace_root`,
//! `not_absolute`, `not_found`, `outside_workspace_root`, `not_a_directory`.

mod browse;
mod scan;
pub(crate) mod scope;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::RwLock;
use skein_proto::workspaces::{WorkspaceBrowse, WorkspaceList};

/// How many levels below the root the scan looks for checkouts.
pub const SCAN_DEPTH: usize = 3;
/// The most checkouts one `list` returns before it reports `truncated`.
pub const MAX_ENTRIES: usize = 500;

/// The configured workspace root, canonical, or none. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Workspaces {
    root: Arc<RwLock<Option<PathBuf>>>,
}

impl Workspaces {
    /// No root: `list` answers an empty list and `browse` refuses.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Validates and canonicalizes a configured root. On Windows the result
    /// carries no `\\?\` prefix unless the path needs one (`dunce`).
    ///
    /// # Errors
    /// A message when the folder does not exist or is not a directory.
    pub fn configure(root: &Path) -> Result<Self, String> {
        let workspaces = Self::none();
        workspaces.install_canonical(Some(canonical_root(root)?));
        Ok(workspaces)
    }

    /// Changes the root for this value and every clone of it, `None` clears it.
    /// `root` is already canonical, as [`Self::configure`] makes it; the disk
    /// is not read.
    pub(crate) fn install_canonical(&self, root: Option<PathBuf>) {
        *self.root.write() = root;
    }

    /// A snapshot of the canonical root, if configured.
    #[must_use]
    pub fn root(&self) -> Option<PathBuf> {
        self.root.read().clone()
    }

    /// The main checkouts under the root.
    #[must_use]
    pub fn list(&self) -> WorkspaceList {
        self.list_capped(MAX_ENTRIES)
    }

    pub(crate) fn list_capped(&self, cap: usize) -> WorkspaceList {
        let Some(root) = self.root() else {
            return WorkspaceList {
                root: None,
                entries: Vec::new(),
                truncated: false,
            };
        };
        let (entries, truncated) = scan::scan(&root, SCAN_DEPTH, cap);
        WorkspaceList {
            root: Some(path_string(&root)),
            entries,
            truncated,
        }
    }

    /// The sub-directories of `path`, an absolute path that is the root or
    /// under it.
    ///
    /// # Errors
    /// A refusal code, see the module docs.
    pub fn browse(&self, path: &str) -> Result<WorkspaceBrowse, String> {
        let root = self.root().ok_or("no_workspace_root")?;
        browse::browse(&root, path)
    }
}

fn canonical_root(root: &Path) -> Result<PathBuf, String> {
    let canonical = dunce::canonicalize(root)
        .map_err(|e| format!("workspace root {} is not usable: {e}", root.display()))?;
    if !canonical.is_dir() {
        return Err(format!(
            "workspace root {} is not a directory",
            root.display()
        ));
    }
    Ok(canonical)
}

pub(crate) fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub(crate) fn is_hidden_or_ignored(name: &str) -> bool {
    name.starts_with('.')
        || crate::review::DEFAULT_IGNORED_DIRS
            .iter()
            .any(|d| d.eq_ignore_ascii_case(name))
}
