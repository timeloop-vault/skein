//! A hostile folder: links, sizes, broken files, huge directories, remote
//! paths, and what the item texts are cut down to.

use std::fs;
use std::path::Path;

use serde_json::json;
use skein_proto::folder_trust::BringsKind;

use super::{Fixture, items, write};

/// A link to a directory: a junction on Windows when symlinks need a
/// privilege. `false` when neither can be made.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .is_ok_and(|out| out.status.success())
    }
}

fn link_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

#[test]
fn a_linked_settings_file_is_not_read() {
    let f = Fixture::new();
    let target = f.root.join("elsewhere.json");
    write(&target, r#"{"env":{"LINKED":""}}"#);
    fs::create_dir(f.work.join(".claude")).unwrap();
    if !link_file(&target, &f.work.join(".claude/settings.json")) {
        // Windows without the symlink privilege.
        return;
    }
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Env), []);
    assert_eq!(
        found.uninspected,
        [".claude/settings.json: not a regular file"]
    );
}

#[test]
fn a_linked_claude_directory_is_not_entered() {
    let f = Fixture::new();
    let target = f.root.join("elsewhere");
    write(&target.join("settings.json"), r#"{"env":{"LINKED":""}}"#);
    write(&target.join("commands/c.md"), "---\nhooks: x\n---\n");
    write(&target.join("loop.md"), "go");
    if !link_dir(&target, &f.work.join(".claude")) {
        return;
    }
    let found = f.inspect();
    for kind in [BringsKind::Env, BringsKind::Hooks, BringsKind::Other] {
        assert_eq!(f.rows(&found, &kind), [], "{kind:?}");
    }
    assert_eq!(
        found.uninspected,
        [".claude: linked directory, not followed"]
    );
}

#[test]
fn linked_directories_below_claude_are_not_entered() {
    let f = Fixture::new();
    let target = f.root.join("elsewhere");
    write(&target.join("SKILL.md"), "---\nhooks: x\n---\n");
    fs::create_dir_all(f.work.join(".claude/skills")).unwrap();
    fs::create_dir_all(f.work.join(".claude/commands")).unwrap();
    if !link_dir(&target, &f.work.join(".claude/skills/s"))
        || !link_dir(&target, &f.work.join(".claude/commands/d"))
        || !link_dir(&target, &f.work.join(".claude/agents"))
    {
        return;
    }
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Hooks), []);
    let mut uninspected = found.uninspected;
    uninspected.sort();
    assert_eq!(
        uninspected,
        [
            ".claude/agents: linked directory, not followed",
            ".claude/commands/d: link, not followed",
            ".claude/skills/s: link, not followed",
        ]
    );
}

#[test]
fn json_is_read_up_to_one_mebibyte() {
    let f = Fixture::new();
    let body = r#"{"env":{"A":""}}"#;
    let pad = |len: usize| format!("{body}{}", " ".repeat(len - body.len()));
    f.settings(&pad(1024 * 1024));
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Env).len(), 1);
    assert_eq!(found.uninspected, [""; 0]);

    f.settings(&pad(1024 * 1024 + 1));
    f.write(".mcp.json", &pad(1024 * 1024 + 1));
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Env), []);
    assert_eq!(
        found.uninspected,
        [".claude/settings.json: too large", ".mcp.json: too large"]
    );
}

#[test]
fn what_is_not_a_json_object_is_listed() {
    for text in ["", "{", "[]", "\"x\"", "null", "{} {}"] {
        let f = Fixture::new();
        f.settings(text);
        f.write(".mcp.json", text);
        assert_eq!(
            f.inspect().uninspected,
            [
                ".claude/settings.json: not valid JSON",
                ".mcp.json: not valid JSON"
            ],
            "{text:?}"
        );
    }
}

#[test]
fn a_directory_in_place_of_a_file_is_listed() {
    let f = Fixture::new();
    fs::create_dir_all(f.work.join(".claude/settings.json")).unwrap();
    assert_eq!(
        f.inspect().uninspected,
        [".claude/settings.json: not a regular file"]
    );
}

#[test]
fn a_directory_is_looked_at_up_to_its_first_500_names() {
    let f = Fixture::new();
    for i in 0..499 {
        f.write(&format!(".claude/commands/m{i:03}.md"), "");
    }
    f.write(".claude/commands/a.md", "---\nhooks: x\n---\n");
    f.write(".claude/commands/z.md", "---\nhooks: x\n---\n");
    let found = f.inspect();
    assert_eq!(found.uninspected, [".claude/commands: too many entries"]);
    let labels: Vec<_> = f
        .rows(&found, &BringsKind::Hooks)
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(labels, ["hooks in command a"]);
}

#[test]
fn all_directories_share_one_entry_budget() {
    let f = Fixture::new();
    for d in 0..11 {
        let dir = f.work.join(format!(".claude/commands/d{d:02}"));
        fs::create_dir_all(&dir).unwrap();
        for i in 0..500 {
            fs::write(dir.join(format!("{i:03}.md")), "").unwrap();
        }
    }
    f.write(".claude/agents/late.md", "---\nhooks: x\n---\n");
    let found = f.inspect();
    // 11 directories and 9 full ones use 4511; the tenth gets the rest.
    assert_eq!(
        found.uninspected,
        [
            ".claude/commands/d09: too many entries",
            ".claude/commands/d10: too many entries",
            ".claude/agents: too many entries",
        ]
    );
    assert_eq!(f.rows(&found, &BringsKind::Hooks), []);
}

#[cfg(windows)]
#[test]
fn a_remote_folder_is_not_touched() {
    use std::time::{Duration, Instant};

    use super::super::inspect_folder;

    for cwd in [
        r"\\server\share\x",
        r"\\?\UNC\server\share\x",
        r"\\.\pipe\x",
    ] {
        let started = Instant::now();
        let found = inspect_folder(Path::new(cwd), None, None);
        assert!(started.elapsed() < Duration::from_secs(2), "{cwd}");
        assert!(found.groups.is_empty(), "{cwd}");
        assert_eq!(found.uninspected.len(), 1, "{cwd}");
        assert!(
            found.uninspected[0].ends_with(": network or device path, not inspected"),
            "{}",
            found.uninspected[0]
        );
    }
}

#[cfg(windows)]
#[test]
fn a_remote_root_is_listed_and_the_folder_still_inspected() {
    let f = Fixture::new();
    f.settings(r#"{"env":{"A":""}}"#);
    let found = f.inspect_at(&f.work, Some(Path::new(r"\\server\share\r")), None);
    assert_eq!(f.rows(&found, &BringsKind::Env).len(), 1);
    assert_eq!(
        found.uninspected,
        ["//server/share/r: network or device path, not inspected"]
    );
}

#[cfg(windows)]
#[test]
fn a_remote_folder_is_named_in_its_line() {
    use super::super::inspect_folder;

    let found = inspect_folder(Path::new(r"\\server\share\x"), None, None);
    assert_eq!(
        found.uninspected,
        ["//server/share/x: network or device path, not inspected"]
    );
}

/// The one environment variable name shown for `name`.
fn label_of(name: &str) -> String {
    let f = Fixture::new();
    f.settings(&json!({ "env": { name: "" } }).to_string());
    items(&f.inspect(), &BringsKind::Env)[0].label.clone()
}

#[test]
fn texts_are_cut_at_300_characters() {
    for unit in ["a", "é", "€", "😀"] {
        assert_eq!(label_of(&unit.repeat(300)), unit.repeat(300));
        assert_eq!(
            label_of(&unit.repeat(301)),
            format!("{}…", unit.repeat(300))
        );
    }
    let f = Fixture::new();
    f.settings(&json!({ "apiKeyHelper": "é".repeat(5000) }).to_string());
    let found = f.inspect();
    let detail = items(&found, &BringsKind::Helpers)[0].detail.clone();
    assert_eq!(detail, Some(format!("{}…", "é".repeat(300))));
}

#[test]
fn control_and_bidi_characters_do_not_survive() {
    assert_eq!(label_of("a\nb\r\tc\u{7}\u{1b}\u{85}d"), "a b  c   d");
    for mark in [
        '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}',
        '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ] {
        assert_eq!(label_of(&format!("a{mark}b")), "ab", "{mark:?}");
    }
    let f = Fixture::new();
    f.settings(&json!({ "apiKeyHelper": "rm\u{202e}\n-rf" }).to_string());
    let found = f.inspect();
    let detail = items(&found, &BringsKind::Helpers)[0].detail.clone();
    assert_eq!(detail.as_deref(), Some("rm -rf"));
}

#[test]
fn the_arabic_letter_mark_is_stripped() {
    assert_eq!(label_of("a\u{61c}b"), "ab");
    assert_eq!(label_of("a\u{2028}b"), "a b");
    assert_eq!(label_of("a\u{2066}b"), "ab");
}

#[test]
fn a_group_lists_40_items_and_counts_all() {
    let f = Fixture::new();
    let names = |prefix: &str, n: usize| -> serde_json::Map<String, serde_json::Value> {
        (0..n)
            .map(|i| (format!("{prefix}{i:02}"), json!("")))
            .collect()
    };
    f.settings(&json!({ "env": names("A", 30) }).to_string());
    f.write(
        ".claude/settings.local.json",
        &json!({ "env": names("B", 25) }).to_string(),
    );
    let found = f.inspect();
    let env = found
        .groups
        .iter()
        .find(|g| g.kind == BringsKind::Env)
        .unwrap();
    assert_eq!((env.total, env.items.len()), (55, 40));
}
