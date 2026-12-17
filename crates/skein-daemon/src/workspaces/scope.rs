//! The canonicalize step shared by `browse` and the remote path-scope check
//! (`dispatch/remote_scope`, #982): an absolute path, resolved by the OS
//! (symlinks, junctions and `..`), with an io failure mapped to a bare
//! refusal code.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The refusal code for an io failure on a path.
pub(crate) fn io_code(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotADirectory => "not_a_directory",
        ErrorKind::NotFound => "not_found",
        ErrorKind::PermissionDenied => "permission_denied",
        _ => "unreadable",
    }
}

/// `path` must be absolute and exist; returns its canonical form (`dunce`, so
/// no `\\?\` prefix on Windows unless needed).
///
/// # Errors
/// `not_absolute`, or the code of the io failure ([`io_code`]).
pub(crate) fn canonical_absolute(path: &str) -> Result<PathBuf, String> {
    let requested = Path::new(path);
    if !requested.is_absolute() {
        return Err("not_absolute".into());
    }
    dunce::canonicalize(requested).map_err(|e| io_code(e.kind()).to_owned())
}
