//! A path string read as Windows would read it: strings only, no disk and no
//! `std::path` parsing, so it compiles and is tested on every OS. The remote
//! path rule (`dispatch/remote_scope`) uses it to screen a client's path before
//! the disk is touched and to screen the links along it ([`screen_links`]),
//! and `workspaces::scope::is_under` to compare paths whether or not they
//! carry the `\\?\` prefix.
//!
//! Only the exact four characters `\\?\`, or `\??\` (the NT spelling a link's
//! target can be reported in), start a verbatim path, where `\` alone separates
//! names. Everywhere else `/` and `\` both do, so `//?/C:/x` is a device path,
//! not a verbatim one.

mod links;
#[cfg(test)]
mod links_edge_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod tests;

pub(crate) use links::{Entry, screen_links, verbatim_spelling};

const OUTSIDE: &str = "outside_remote_scope";

/// What kind of path a string is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// `\\?\C:\...` (or `\??\`, in this and the next two)
    VerbatimDisk,
    /// `\\?\UNC\server\share\...`
    VerbatimUnc,
    /// Any other `\\?\`: `Volume{..}`, `GLOBALROOT`, ...
    VerbatimOther,
    /// `\\.\...`, and `//?/...` or a mixed spelling of either.
    Device,
    /// `\\server\share\...`
    Unc,
    /// `C:\...`
    Disk,
    /// `C:x`
    DriveRelative,
    /// `\x`
    Rooted,
    Relative,
}

/// A location, for comparison: the anchor (`C:`, or `\\server\share`) and the
/// names below it, ASCII case folded: Unicode folding would give two NTFS names
/// one key (the Kelvin sign and `k`). A plain and a verbatim spelling of one
/// location have the same key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    anchor: String,
    names: Vec<String>,
}

impl Key {
    /// Component-wise: `C:\ws-evil` is not under `C:\ws`.
    pub(crate) fn is_under(&self, root: &Key) -> bool {
        self.anchor == root.anchor && self.names.starts_with(&root.names)
    }

    /// A bare filesystem root: a drive or a share and nothing below it.
    pub(crate) fn is_root(&self) -> bool {
        self.names.is_empty()
    }
}

/// A parsed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WinPath {
    pub(crate) shape: Shape,
    /// A verbatim path with an empty name, `.`, `..` or a `/` in a name: the
    /// text means something else once the prefix is dropped.
    pub(crate) literal_hazard: bool,
    /// None for a shape with no drive or share anchor to compare, for a
    /// literal hazard, for a `..` above the anchor and for a share path with
    /// no share.
    pub(crate) key: Option<Key>,
}

impl WinPath {
    fn new(shape: Shape, key: Option<Key>) -> Self {
        Self {
            shape,
            literal_hazard: false,
            key,
        }
    }
}

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

fn is_drive(s: &str) -> bool {
    matches!(s.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

/// ASCII folding only: a server name is what gets contacted, and Unicode
/// folding would let another name (the Kelvin sign for `k`) pass as it.
fn share_anchor(server: &str, share: &str) -> Option<String> {
    let usable = |s: &str| !matches!(s, "" | "." | "..");
    (usable(server) && usable(share)).then(|| {
        format!(
            r"\\{}\{}",
            server.to_ascii_lowercase(),
            share.to_ascii_lowercase()
        )
    })
}

/// The key of a non-verbatim path: `.` and repeated separators dropped, `..`
/// takes the name before it, and none is left to take above the anchor.
fn plain_key<'a>(anchor: String, parts: impl Iterator<Item = &'a str>) -> Option<Key> {
    let mut names = Vec::new();
    for part in parts {
        match part {
            "" | "." => {}
            ".." => {
                names.pop()?;
            }
            name => names.push(name.to_ascii_lowercase()),
        }
    }
    Some(Key { anchor, names })
}

/// `rest` follows `\\?\` or `\??\`.
fn verbatim(rest: &str) -> WinPath {
    let mut parts: Vec<&str> = rest.split('\\').collect();
    let (shape, anchor, skip) = match parts.as_slice() {
        [unc, tail @ ..] if unc.eq_ignore_ascii_case("UNC") => {
            let anchor = match tail {
                [server, share, ..] => share_anchor(server, share),
                _ => None,
            };
            (Shape::VerbatimUnc, anchor, 3)
        }
        // `\\?\C:` without a `\` is the volume, not its root folder.
        [drive, _, ..] if is_drive(drive) => {
            (Shape::VerbatimDisk, Some(drive.to_ascii_uppercase()), 1)
        }
        _ => return WinPath::new(Shape::VerbatimOther, None),
    };
    // One trailing `\` changes nothing.
    if parts.last() == Some(&"") {
        parts.pop();
    }
    let literal_hazard = parts
        .iter()
        .skip(1)
        .any(|n| matches!(*n, "" | "." | "..") || n.contains('/'));
    let key = anchor.filter(|_| !literal_hazard).map(|anchor| Key {
        anchor,
        names: parts
            .iter()
            .skip(skip)
            .map(|n| n.to_ascii_lowercase())
            .collect(),
    });
    WinPath {
        shape,
        literal_hazard,
        key,
    }
}

pub(crate) fn parse(path: &str) -> WinPath {
    let verbatim_rest = path
        .strip_prefix(r"\\?\")
        .or_else(|| path.strip_prefix(r"\??\"));
    if let Some(rest) = verbatim_rest {
        return verbatim(rest);
    }
    let mut chars = path.chars();
    let first = chars.next();
    if first.is_some_and(is_separator) {
        if !chars.next().is_some_and(is_separator) {
            return WinPath::new(Shape::Rooted, None);
        }
        let mut parts = chars.as_str().split(is_separator);
        let server = parts.next().unwrap_or_default();
        if server == "." || server == "?" {
            return WinPath::new(Shape::Device, None);
        }
        let share = parts.next().unwrap_or_default();
        let key = share_anchor(server, share).and_then(|a| plain_key(a, parts));
        return WinPath::new(Shape::Unc, key);
    }
    match path.as_bytes() {
        [letter, b':', tail @ ..] if letter.is_ascii_alphabetic() => {
            if matches!(tail.first(), Some(b'\\' | b'/')) {
                let anchor = path[..2].to_ascii_uppercase();
                let key = plain_key(anchor, path[3..].split(is_separator));
                WinPath::new(Shape::Disk, key)
            } else {
                WinPath::new(Shape::DriveRelative, None)
            }
        }
        _ => WinPath::new(Shape::Relative, None),
    }
}

/// The comparison key of `path`, if it has one ([`WinPath::key`]).
pub(crate) fn key(path: &str) -> Option<Key> {
    parse(path).key
}

/// Whether a path a remote client named may go to disk at all. A drive path
/// may. A share path may only under one of `roots` (a scope that itself lives
/// on that share): Windows contacts the server to look, and can hand it the
/// user's credentials. Device and other verbatim paths never may.
///
/// # Errors
/// `not_absolute`, or `outside_remote_scope`.
pub(crate) fn pre_disk(path: &str, roots: &[Key]) -> Result<(), &'static str> {
    let parsed = parse(path);
    let allowed = match parsed.shape {
        Shape::DriveRelative | Shape::Rooted | Shape::Relative => return Err("not_absolute"),
        Shape::Device | Shape::VerbatimOther => false,
        Shape::Disk | Shape::VerbatimDisk => parsed.key.is_some(),
        Shape::Unc | Shape::VerbatimUnc => parsed
            .key
            .is_some_and(|k| roots.iter().any(|r| k.is_under(r))),
    };
    if allowed { Ok(()) } else { Err(OUTSIDE) }
}
