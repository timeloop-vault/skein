//! What would a folder bring to a Claude session (#1120)? A pure, read-only
//! inspection of the folder's own files, for the trust card.
//!
//! [`read`] is the only module that touches the disk; [`settings`], [`mcp`]
//! and [`markdown`] say what each file means. The files may hold secrets:
//! nothing here logs their content, and env values never become items.

mod markdown;
mod mcp;
mod read;
mod settings;

#[cfg(test)]
mod tests;

use std::path::Path;

use serde_json::Value;
use skein_proto::folder_trust::{BringsGroup, BringsItem, BringsKind};

use self::read::{FILE_CAP, Scan};
use super::trust::is_unc_or_device;
use crate::room_paths::strip_verbatim;

/// The most items one group lists; its `total` counts all.
const ITEM_CAP: usize = 40;
/// The most characters of a label or a detail.
const TEXT_CAP: usize = 300;

/// The kinds in the order the groups are returned, which is their declaration
/// order: [`Found::push`] indexes by it.
const KINDS: [BringsKind; 7] = [
    BringsKind::Hooks,
    BringsKind::McpServers,
    BringsKind::Helpers,
    BringsKind::Env,
    BringsKind::PreApproved,
    BringsKind::Plugins,
    BringsKind::Other,
];

pub(crate) struct Inspection {
    /// Only non-empty groups, in [`BringsKind`] declaration order.
    pub groups: Vec<BringsGroup>,
    /// `"<path>: <why>"` for what exists but could not be inspected.
    pub uninspected: Vec<String>,
    /// SHA-256 over everything read; see [`read::Scan`].
    pub digest: [u8; 32],
}

/// The items found so far.
struct Found(Vec<BringsGroup>);

impl Found {
    fn new() -> Self {
        let empty = |kind| BringsGroup {
            kind,
            total: 0,
            items: Vec::new(),
        };
        Self(KINDS.into_iter().map(empty).collect())
    }

    fn push(&mut self, kind: BringsKind, label: &str, detail: Option<&str>, source: &str) {
        let group = &mut self.0[kind as usize];
        group.total = group.total.saturating_add(1);
        if group.items.len() < ITEM_CAP {
            group.items.push(BringsItem {
                label: clean(label),
                detail: detail.map(clean),
                source: source.to_owned(),
            });
        }
    }
}

/// The characters of `text` as one line: controls and line or paragraph
/// separators become spaces, and the format marks that reorder or hide text on
/// screen are dropped so that it cannot be disguised.
pub(crate) fn plain_chars(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{61c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{2069}'
                    | '\u{feff}'
            )
        })
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
}

/// [`plain_chars`], cut to at most [`TEXT_CAP`] characters.
fn clean(text: &str) -> String {
    let mut chars = plain_chars(text);
    let mut out: String = chars.by_ref().take(TEXT_CAP).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// The JSON object in `root`/`parts`, with the path it is shown as.
fn read_object(scan: &mut Scan, root: &Path, parts: &[&str]) -> Option<(Value, String)> {
    let (path, meta) = scan.find(root, parts)?;
    let (bytes, _) = scan.read(&path, &meta, FILE_CAP, false)?;
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    match serde_json::from_slice::<Value>(json) {
        Ok(value) if value.is_object() => Some((value, scan.display(&path))),
        _ => {
            scan.note(&path, "not valid JSON");
            None
        }
    }
}

/// Files whose presence alone is reported. They are read only for the digest.
fn presence(scan: &mut Scan, found: &mut Found, cwd: &Path) {
    for entry in scan.list(cwd, &[".claude", "workflows"]) {
        let is_script = entry
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("js"));
        if is_script {
            let label = format!("workflow {}", entry.name.to_string_lossy());
            present(scan, found, &entry.path, &label);
        }
    }
    for name in ["scheduled_tasks.json", "loop.md"] {
        if let Some((path, _)) = scan.find(cwd, &[".claude", name]) {
            present(scan, found, &path, name);
        }
    }
}

fn present(scan: &mut Scan, found: &mut Found, path: &Path, label: &str) {
    found.push(BringsKind::Other, label, None, &scan.display(path));
    if let Some(meta) = scan.metadata(path) {
        scan.read(path, &meta, FILE_CAP, false);
    }
}

/// Inspects the folder `cwd` and what a session there would pick up from
/// above it. `repo_root` and `main_root` are those of
/// [`super::trust::trust_roots`].
pub(crate) fn inspect_folder(
    cwd: &Path,
    repo_root: Option<&Path>,
    main_root: Option<&Path>,
) -> Inspection {
    inspect_folder_below(cwd, repo_root, main_root, None)
}

/// [`inspect_folder`] whose walk up for `.mcp.json` stops after `ceiling`, so
/// that a test reads nothing above its temp dir.
pub(crate) fn inspect_folder_below(
    cwd: &Path,
    repo_root: Option<&Path>,
    main_root: Option<&Path>,
    ceiling: Option<&Path>,
) -> Inspection {
    let mut found = Found::new();
    // Looked up by name alone first: resolving a UNC path already contacts
    // its host.
    let remote = |path: &Path| is_unc_or_device(&strip_verbatim(&path.to_string_lossy()));
    if remote(cwd) {
        let mut scan = Scan::new(cwd.to_path_buf());
        scan.note(cwd, "network or device path, not inspected");
        return finish(scan, found);
    }
    let resolved = dunce::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mut scan = Scan::new(resolved.clone());
    if remote(&resolved) {
        scan.note(&resolved, "network or device path, not inspected");
        return finish(scan, found);
    }

    let mut unknown = Vec::new();
    for name in ["settings.json", "settings.local.json"] {
        settings::inspect(&mut scan, &mut found, &mut unknown, &resolved, name);
    }
    let mut seen = vec![resolved.as_path()];
    for root in [repo_root, main_root].into_iter().flatten() {
        if seen.contains(&root) {
            continue;
        }
        seen.push(root);
        if remote(root) {
            scan.note(root, "network or device path, not inspected");
        } else {
            let name = "settings.local.json";
            settings::inspect(&mut scan, &mut found, &mut unknown, root, name);
        }
    }

    for dir in resolved.ancestors() {
        mcp::inspect(&mut scan, &mut found, dir);
        if Some(dir) == ceiling {
            break;
        }
    }

    // Up to the repository's root; only `cwd` outside one.
    let top = repo_root
        .filter(|root| resolved.starts_with(root))
        .unwrap_or(&resolved);
    for dir in resolved.ancestors() {
        markdown::inspect(&mut scan, &mut found, dir);
        if dir == top {
            break;
        }
    }

    presence(&mut scan, &mut found, &resolved);
    // Last, so that junk keys cannot push a known item out of the shown list.
    for (key, source) in &unknown {
        found.push(BringsKind::Other, key, None, source);
    }
    finish(scan, found)
}

fn finish(scan: Scan, found: Found) -> Inspection {
    let (uninspected, digest) = scan.finish();
    let groups: Vec<_> = found.0.into_iter().filter(|g| g.total > 0).collect();
    tracing::debug!(
        groups = groups.len(),
        uninspected = uninspected.len(),
        "structured: folder inspected"
    );
    Inspection {
        groups,
        uninspected,
        digest,
    }
}
