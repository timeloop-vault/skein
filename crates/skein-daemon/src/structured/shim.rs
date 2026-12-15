//! Finding the native program an npm `claude.cmd` shim starts.
//!
//! The adapter (Node) spawns `CLAUDE_CODE_EXECUTABLE` without a shell, and
//! Node refuses `.cmd`/`.bat` files (`spawn EINVAL`). The npm shim only
//! forwards to a native `claude.exe`, so that exe is what the adapter gets.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
#[path = "shim_tests.rs"]
mod tests;

/// How much of a shim is read: real ones are well under 1 KiB.
const MAX_SHIM_BYTES: u64 = 64 * 1024;

/// The `.exe` a cmd-shim script starts, with its `%dp0%` / `%~dp0` replaced
/// by `shim_dir`. Only the exact npm shape qualifies: the LAST non-blank line
/// (trimmed) is one double-quoted token that starts with `%dp0%` or `%~dp0`
/// (any case) and ends in `.exe` (any case), followed only by whitespace and
/// `%*`, with nothing before the opening quote. Anything else is `None`: a
/// hand-written wrapper with flags, env setup or a trailing line would lose
/// them if run as the bare exe, and a JS shim runs `node` on a `.js` file.
/// A relative part with a `:` in any segment is refused too (a drive segment
/// pushed onto a path replaces all of it).
#[must_use]
pub fn shim_target(shim_text: &str, shim_dir: &Path) -> Option<PathBuf> {
    let last = shim_text
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    let (token, tail) = last.strip_prefix('"')?.split_once('"')?;
    if tail.trim() != "%*" {
        return None;
    }
    let rest = strip_dp0(token).filter(|r| r.to_ascii_lowercase().ends_with(".exe"))?;
    if rest.contains(':') {
        return None;
    }
    let mut path = shim_dir.to_path_buf();
    for part in rest.split(['\\', '/']).filter(|p| !p.is_empty()) {
        path.push(part);
    }
    Some(fold_dots(&path))
}

/// `token` without a leading `%dp0%` or `%~dp0` (any case), else `None`.
fn strip_dp0(token: &str) -> Option<&str> {
    ["%dp0%", "%~dp0"].iter().find_map(|prefix| {
        let head = token.get(..prefix.len())?;
        head.eq_ignore_ascii_case(prefix)
            .then(|| &token[prefix.len()..])
    })
}

/// Resolve `.` and `..` lexically: canonicalizing would give `\\?\` paths.
fn fold_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The native program behind `program` when it is a `.cmd`/`.bat` npm shim
/// whose target exists; `None` otherwise.
#[must_use]
pub fn resolve_shim(program: &Path) -> Option<PathBuf> {
    let ext = program.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("cmd") && !ext.eq_ignore_ascii_case("bat") {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(program)
        .ok()?
        .take(MAX_SHIM_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let target = shim_target(&text, program.parent()?)?;
    target.is_file().then_some(target)
}
