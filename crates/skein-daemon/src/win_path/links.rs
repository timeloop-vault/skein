//! The link screen: Windows follows a link in the middle of a path as part of
//! any call on it, and one that targets a share makes it contact that server.
//! So the path is walked one part at a time and every link's target is screened
//! as a string before anything goes through the link. Strings and a lookup
//! closure only, like the rest of `win_path`.

use super::{Key, Shape, WinPath, parse, pre_disk};

const OUTSIDE: &str = "outside_remote_scope";
const MAX_HOPS: usize = 32;

/// What is at a path, without following its last part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    /// There, and not a link.
    Plain,
    Missing,
    /// A symlink or junction, with its target as stored.
    Link(String),
}

/// A disk or share path cut into its anchor and the names below it, as
/// written: a verbatim spelling stays verbatim, so names are taken literally.
struct Parts {
    anchor: String,
    names: Vec<String>,
    verbatim: bool,
}

impl Parts {
    /// `path` has passed [`pre_disk`].
    fn of(path: &str) -> Result<Self, &'static str> {
        let WinPath { shape, .. } = parse(path);
        let verbatim = matches!(shape, Shape::VerbatimDisk | Shape::VerbatimUnc);
        let body = match shape {
            // `\\?\` or `\??\`.
            Shape::VerbatimDisk | Shape::VerbatimUnc => &path[4..],
            Shape::Unc => &path[2..],
            Shape::Disk => path,
            _ => return Err(OUTSIDE),
        };
        let mut parts = body.split(|c| c == '\\' || (!verbatim && c == '/'));
        let mut next = || parts.next().ok_or(OUTSIDE);
        let anchor = match shape {
            Shape::Disk => next()?.to_owned(),
            Shape::VerbatimDisk => format!(r"\\?\{}", next()?),
            Shape::Unc => format!(r"\\{}\{}", next()?, next()?),
            _ => {
                next()?; // `UNC`
                format!(r"\\?\UNC\{}\{}", next()?, next()?)
            }
        };
        let mut names = Vec::new();
        for part in parts {
            match part {
                "" | "." => {}
                ".." => {
                    names.pop().ok_or(OUTSIDE)?;
                }
                name => names.push(name.to_owned()),
            }
        }
        Ok(Self {
            anchor,
            names,
            verbatim,
        })
    }

    /// The anchor and the first `n` names.
    fn prefix(&self, n: usize) -> String {
        let mut prefix = self.anchor.clone();
        for name in &self.names[..n] {
            prefix.push('\\');
            prefix.push_str(name);
        }
        prefix
    }

    /// Where the link that is name `at` points, as a full path. A relative
    /// target starts at the link's folder, a rooted one at its drive or share.
    fn target(&self, at: usize, target: &str) -> String {
        let from = match parse(target).shape {
            Shape::Relative => format!("{}\\", self.prefix(at)),
            Shape::Rooted => self.anchor.clone(),
            _ => return target.to_owned(),
        };
        // Joined under plain rules, where `.` and `..` mean something.
        let from = match from.strip_prefix(r"\\?\UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => from.strip_prefix(r"\\?\").unwrap_or(&from).to_owned(),
        };
        from + target
    }
}

/// `path` spelled so that every name in it is literal (`\\?\C:\...`, or
/// `\\?\UNC\server\share\...`), for a lookup: a plain prefix ending in a DOS
/// device name is read as the device by older Windows. `.` and `..` are
/// resolved. A verbatim path, and one that is neither a disk nor a share path,
/// is returned as is.
pub(crate) fn verbatim_spelling(path: &str) -> String {
    let Ok(parts) = Parts::of(path) else {
        return path.to_owned();
    };
    if parts.verbatim {
        return path.to_owned();
    }
    let mut out = match parts.anchor.strip_prefix(r"\\") {
        Some(share) => format!(r"\\?\UNC\{share}"),
        None => format!(r"\\?\{}", parts.anchor),
    };
    // Without a `\`, `\\?\C:` is the volume, not its root folder.
    if parts.names.is_empty() {
        out.push('\\');
    }
    for name in &parts.names {
        out.push('\\');
        out.push_str(name);
    }
    out
}

/// A target in the NT object namespace. It parses as a rooted path, which would
/// be joined to the link's drive, and it can name a share.
fn is_raw_nt(target: &str) -> bool {
    [r"\Device\", r"\DosDevices\", r"\GLOBAL??\", r"\GLOBALROOT\"]
        .iter()
        .any(|p| {
            target
                .get(..p.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(p))
        })
}

/// The target of a volume mounted into a folder: `\??\Volume{GUID}\` (or under
/// `\\?\`) and nothing below it. A GUID names a local volume, so nothing is
/// contacted.
fn is_volume_root(target: &str) -> bool {
    let Some(name) = target
        .strip_prefix(r"\??\")
        .or_else(|| target.strip_prefix(r"\\?\"))
    else {
        return false;
    };
    let name = name.strip_suffix('\\').unwrap_or(name);
    let Some((head, rest)) = name.split_at_checked(7) else {
        return false;
    };
    let Some(guid) = rest.strip_suffix('}') else {
        return false;
    };
    head.eq_ignore_ascii_case("Volume{")
        && guid.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && guid.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
}

/// Walks `path` from its anchor down, asking `look_up` about each prefix, and
/// refuses before anything goes through a link to a place [`pre_disk`] would
/// not let a client name. The walk goes on from each link's target and ends at
/// the first missing part. `look_up` is only asked about a prefix whose earlier
/// parts are not links. A mounted volume counts as a folder: the walk goes on
/// along `path`, not into the target, so a later rooted target (`\x`), which
/// starts at that volume's root, is refused. Passing says nothing about scope:
/// the caller still canonicalizes and compares.
///
/// The closure must take each name literally ([`verbatim_spelling`]), so the
/// last name of a plain `path` is cut here as Windows would cut it (trailing
/// dots and spaces). Whether a name of `path` is plain goes by the spelling of
/// `path`, whatever its links' targets are spelled like. Names from a link's
/// target stay as stored.
///
/// A name with a `:`, in `path` or in a link's target, is refused before it is
/// looked up: Windows reads it as a stream of what is named before the colon.
/// After a mounted volume a relative target with `..` is refused too, as
/// Windows may climb inside the volume and not along `path`.
///
/// # Errors
/// `outside_remote_scope` for a link to a share off `roots`, a device, an NT
/// namespace path or anything else `pre_disk` refuses, and for a rooted target,
/// or a relative one with `..`, after a mounted volume; `unreadable` past 32
/// links; `not_found` for a name with a `:`, for a
/// plain-spelled folder name ending in `.` or a space (looked up on its own,
/// Windows trims it to another name), and for a plain `path` whose last name
/// is only dots and spaces, or ends in one with more written after it (a
/// separator, `.` or `..`); else what `look_up` returned.
pub(crate) fn screen_links(
    path: &str,
    roots: &[Key],
    mut look_up: impl FnMut(&str) -> Result<Entry, &'static str>,
) -> Result<(), &'static str> {
    pre_disk(path, roots)?;
    let mut parts = Parts::of(path)?;
    if parts.names.iter().any(|n| n.contains(':')) {
        return Err("not_found");
    }
    // How many names at the end of the walk are the request's own.
    let mut requested = parts.names.len();
    if !parts.verbatim
        && let Some(last) = parts.names.pop()
    {
        if parts.names.iter().any(|n| n.ends_with(['.', ' '])) {
            return Err("not_found");
        }
        let read = last.trim_end_matches(['.', ' ']);
        // Before a separator Windows keeps more of the name than at the end.
        let written_last = path.rsplit(['\\', '/']).next() == Some(last.as_str());
        if read.is_empty() || (read != last && !written_last) {
            return Err("not_found");
        }
        parts.names.push(read.to_owned());
    }
    let mut mounted = false;
    let mut hops = 0;
    let mut at = 0;
    while at < parts.names.len() {
        let inner = at + 1 < parts.names.len();
        let from_target = at + requested < parts.names.len();
        if inner && from_target && !parts.verbatim && parts.names[at].ends_with(['.', ' ']) {
            return Err("not_found");
        }
        match look_up(&parts.prefix(at + 1))? {
            Entry::Missing => break,
            Entry::Plain => at += 1,
            Entry::Link(target) if is_volume_root(&target) => {
                mounted = true;
                at += 1;
            }
            Entry::Link(target) => {
                hops += 1;
                if hops > MAX_HOPS {
                    return Err("unreadable");
                }
                let leaves_volume = match parse(&target).shape {
                    Shape::Rooted => true,
                    Shape::Relative => target.split(['\\', '/']).any(|n| n == ".."),
                    _ => false,
                };
                if is_raw_nt(&target) || (mounted && leaves_volume) {
                    return Err(OUTSIDE);
                }
                let target = parts.target(at, &target);
                pre_disk(&target, roots).map_err(|_| OUTSIDE)?;
                let mut next = Parts::of(&target)?;
                if next.names.iter().any(|n| n.contains(':')) {
                    return Err("not_found");
                }
                requested = requested.min(parts.names.len() - at - 1);
                next.names.extend(parts.names.drain(at + 1..));
                parts = next;
                at = 0;
            }
        }
    }
    Ok(())
}
