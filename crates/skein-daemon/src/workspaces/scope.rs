//! The path steps shared by `browse`, the remote path-scope check
//! (`dispatch/remote_scope`, #982) and `fs.resolvePaths`: the Windows screen
//! of a path before anything goes through it, and canonicalizing (symlinks,
//! junctions and `..` resolved by the OS), with an io failure mapped to a bare
//! refusal code.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::win_path;

/// Component-wise: is `path` the folder `root` or inside it? Both canonical.
/// On Windows the two are compared by `win_path` keys, because `dunce` keeps
/// the `\\?\` prefix on a long or device-like name under a root that has
/// none, and `Path::starts_with` tells the two apart. A path with no key
/// (a volume GUID, say) falls back to `Path::starts_with`.
pub(crate) fn is_under(path: &Path, root: &Path) -> bool {
    let key = |p: &Path| p.to_str().and_then(win_path::key);
    if cfg!(windows)
        && let (Some(path), Some(root)) = (key(path), key(root))
    {
        return path.is_under(&root);
    }
    path.starts_with(root)
}

/// Windows only (`Ok` elsewhere): refuses a path that may not even be looked
/// at, or that goes through a link to such a place. `roots` are the folders a
/// share path may be under. Call it before anything that follows links.
///
/// # Errors
/// As [`win_path::screen_links`].
pub(crate) fn screen_on_disk(path: &str, roots: &[win_path::Key]) -> Result<(), &'static str> {
    if cfg!(windows) {
        win_path::screen_links(path, roots, look_up)?;
    }
    Ok(())
}

/// What is at `prefix`, for the link screen, asked by its literal spelling.
/// Neither call follows its last part, and the screen has passed the earlier
/// ones.
pub(crate) fn look_up(prefix: &str) -> Result<win_path::Entry, &'static str> {
    let literal = win_path::verbatim_spelling(prefix);
    let at = Path::new(&literal);
    match std::fs::symlink_metadata(at) {
        Ok(m) if m.file_type().is_symlink() => std::fs::read_link(at)
            .map_err(|e| io_code(e.kind()))?
            .into_os_string()
            .into_string()
            .map(win_path::Entry::Link)
            .map_err(|_| "unreadable"),
        Ok(_) => Ok(win_path::Entry::Plain),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(win_path::Entry::Missing),
        Err(e) => Err(io_code(e.kind())),
    }
}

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
