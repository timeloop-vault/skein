//! Checking a workspace root a caller or the stored setting names. Reads the
//! disk, which may hang: call it off the runtime and outside `ops`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::workspaces::Workspaces;

/// What turns an absolute path into its canonical root; a test's may block.
pub(super) type RootCheck = Arc<dyn Fn(&Path) -> Result<PathBuf, String> + Send + Sync>;

/// A workspace root to set; `None` clears it.
pub(super) struct NewRoot(pub(super) Option<PathBuf>);

/// The workspace root `asked` for, checked; `None` when unchanged.
pub(super) async fn new_root(
    asked: Option<String>,
    check: RootCheck,
) -> Result<Option<NewRoot>, String> {
    let Some(path) = asked else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(Some(NewRoot(None)));
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("invalid_workspace_root: the path is not absolute".to_owned());
    }
    tokio::task::spawn_blocking(move || check(&path))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
        .map(|p| Some(NewRoot(Some(p))))
        .map_err(|e| format!("invalid_workspace_root: {e}"))
}

/// The canonical form of an absolute workspace root.
pub(super) fn checked_root(path: &Path) -> Result<PathBuf, String> {
    Workspaces::configure(path)?
        .root()
        .ok_or_else(|| "no root".to_owned())
}
