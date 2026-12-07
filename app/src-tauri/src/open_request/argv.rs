//! The path a command line names (epic #255).

use std::path::{Path, PathBuf};

/// The path a command line names, if any. `args` excludes argv[0].
///
/// Flags are skipped — a Finder launch on older macOS carries
/// `-psn_…`, and a cold toast activation on Windows (#155) is
/// `-Embedding` — and so is anything containing `://`, which is a link
/// the deep-link plugin routes to [`link_action`] instead. Of what is
/// left the last argument wins. A relative path resolves against
/// `cwd`, the directory the *caller* was in, never Skein's own.
///
/// On Windows, one trailing `"` is trimmed from the chosen argument
/// (#393): `skein "C:\dir\"` arrives on argv as `C:\dir"`, because a
/// trailing backslash escapes the closing quote rather than ending it. A
/// literal trailing `"` is legal in a Unix filename, so this is
/// Windows-only. If trimming leaves nothing, the argument is treated as
/// no path at all rather than the cwd.
pub(crate) fn path_from_args<S: AsRef<str>>(args: &[S], cwd: &Path) -> Option<PathBuf> {
    let arg = args
        .iter()
        .map(AsRef::as_ref)
        .filter(|a| !a.is_empty() && !a.starts_with('-') && !a.contains("://"))
        .last()?;
    #[cfg(windows)]
    let arg = arg.strip_suffix('"').unwrap_or(arg);
    if arg.is_empty() {
        return None;
    }
    let path = Path::new(arg);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    })
}
