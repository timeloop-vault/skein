//! What the skills, commands and agents under `.claude/` bring through their
//! frontmatter. Not a YAML parser: only the top-level key names matter, and
//! where in doubt it reports more rather than less.

use std::path::Path;

use skein_proto::folder_trust::BringsKind;

use super::Found;
use super::read::{Entry, MARKDOWN_CAP, Scan};

/// How deep `commands/` and `agents/` are walked.
const DEPTH: usize = 3;

pub(super) fn inspect(scan: &mut Scan, found: &mut Found, dir: &Path) {
    for skill in scan.list(dir, &[".claude", "skills"]) {
        if skill.is_symlink {
            scan.note(&skill.path, "link, not followed");
            continue;
        }
        if !skill.is_dir {
            continue;
        }
        let name = skill.name.to_string_lossy();
        if let Some((path, meta)) = scan.find(&skill.path, &["SKILL.md"])
            && let Some((bytes, cut)) = scan.read(&path, &meta, MARKDOWN_CAP, true)
        {
            frontmatter(scan, found, &path, (&bytes, cut), "skill", &name);
        }
        if let Some((path, meta)) = scan.find(&skill.path, &[".claude-plugin", "plugin.json"]) {
            let label = format!("plugin in skill {name}");
            found.push(BringsKind::Plugins, &label, None, &scan.display(&path));
            scan.read(&path, &meta, super::FILE_CAP, false);
        }
    }
    for (folder, kind) in [("commands", "command"), ("agents", "agent")] {
        let entries = scan.list(dir, &[".claude", folder]);
        walk(scan, found, entries, kind, "", 1);
    }
}

fn walk(
    scan: &mut Scan,
    found: &mut Found,
    entries: Vec<Entry>,
    kind: &str,
    prefix: &str,
    depth: usize,
) {
    for entry in entries {
        let file = entry.name.to_string_lossy();
        if entry.is_symlink {
            scan.note(&entry.path, "link, not followed");
        } else if entry.is_dir {
            if depth < DEPTH {
                let inner = scan.list_dir(&entry.path);
                let prefix = format!("{prefix}{file}/");
                walk(scan, found, inner, kind, &prefix, depth + 1);
            } else {
                scan.note(&entry.path, "nested too deep");
            }
        } else if entry
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        {
            let path = entry.path;
            let Some(meta) = scan.metadata(&path) else {
                continue;
            };
            if let Some((bytes, cut)) = scan.read(&path, &meta, MARKDOWN_CAP, true) {
                let stem = &file[..file.len() - ".md".len()];
                let name = format!("{prefix}{stem}");
                frontmatter(scan, found, &path, (&bytes, cut), kind, &name);
            }
        }
    }
}

/// The frontmatter lines of `text` and whether its closing fence was found.
/// An unclosed block runs to the end.
fn block(text: &str) -> Option<(Vec<&str>, bool)> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut block = Vec::new();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return Some((block, true));
        }
        block.push(line);
    }
    Some((block, false))
}

fn frontmatter(
    scan: &mut Scan,
    found: &mut Found,
    path: &Path,
    (bytes, cut): (&[u8], bool),
    kind: &str,
    name: &str,
) {
    let text = String::from_utf8_lossy(bytes);
    let Some((lines, closed)) = block(&text) else {
        return;
    };
    if cut && !closed {
        scan.note(path, "frontmatter too long");
    }
    let indent = |line: &str| line.len() - line.trim_start().len();
    let content = |line: &&&str| !line.trim().is_empty() && !line.trim_start().starts_with('#');
    // The whole mapping may be indented.
    let top = lines.iter().filter(content).map(|l| indent(l)).min();
    let source = scan.display(path);
    for line in lines.iter().filter(content) {
        if Some(indent(line)) != top {
            continue;
        }
        if line.trim_start().starts_with('{') {
            scan.note(path, "frontmatter not understood");
            continue;
        }
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let rest = rest.trim();
        let value = (!rest.is_empty()).then_some(rest);
        match key.trim().trim_matches(['"', '\'']) {
            "hooks" => {
                let label = format!("hooks in {kind} {name}");
                found.push(BringsKind::Hooks, &label, None, &source);
            }
            "mcpServers" => {
                let label = format!("servers in {kind} {name}");
                found.push(BringsKind::McpServers, &label, None, &source);
            }
            "allowed-tools" => {
                let label = format!("allowed tools in {kind} {name}");
                found.push(BringsKind::PreApproved, &label, value, &source);
            }
            "permissionMode" => {
                let label = format!("permission mode in {kind} {name}");
                found.push(BringsKind::Other, &label, value, &source);
            }
            _ => {}
        }
    }
}
