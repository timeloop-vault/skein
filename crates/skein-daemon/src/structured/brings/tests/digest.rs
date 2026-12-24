//! The digest names the state of the files, and only that.

use std::fs;

use super::{Fixture, write};

const HOOK: &str = r#"{"env":{"K":"one"},"hooks":{"Stop":[{"hooks":[{"command":"run"}]}]}}"#;
const SKILL: &str = ".claude/skills/s/SKILL.md";

fn folder() -> Fixture {
    let f = Fixture::new();
    f.settings(HOOK);
    f.write(SKILL, "---\nallowed-tools: Read\n---\nbody\n");
    f.write(".claude/loop.md", "one");
    f
}

#[test]
fn an_unchanged_folder_has_the_same_digest() {
    let f = folder();
    assert_eq!(f.inspect().digest, f.inspect().digest);
}

#[test]
fn every_change_to_an_inspected_file_changes_it() {
    type Change = fn(&Fixture);
    let changes: [(&str, Change); 10] = [
        ("hook command", |f| {
            f.settings(&HOOK.replace("run", "ran"));
        }),
        ("env value only", |f| {
            f.settings(&HOOK.replace("one", "two"));
        }),
        ("mcp.json in an ancestor", |f| {
            write(&f.root.join(".mcp.json"), r#"{"mcpServers":{}}"#);
        }),
        ("skill frontmatter", |f| {
            f.write(SKILL, "---\nallowed-tools: Bash\n---\nbody\n");
        }),
        ("skill body", |f| {
            f.write(SKILL, "---\nallowed-tools: Read\n---\nBODY\n");
        }),
        ("presence-only content", |f| {
            f.write(".claude/loop.md", "two");
        }),
        ("a skill plugin", |f| {
            f.write(".claude/skills/s/.claude-plugin/plugin.json", "{}");
        }),
        ("a command without frontmatter", |f| {
            f.write(".claude/commands/c.md", "body");
        }),
        ("a file moved", |f| {
            let skills = f.work.join(".claude/skills");
            fs::rename(skills.join("s"), skills.join("t")).unwrap();
        }),
        ("a file removed", |f| {
            fs::remove_file(f.work.join(".claude/loop.md")).unwrap();
        }),
    ];
    for (what, change) in changes {
        let f = folder();
        let before = f.inspect().digest;
        change(&f);
        assert_ne!(f.inspect().digest, before, "{what}");
    }
}

#[test]
fn growth_past_the_markdown_cap_changes_it() {
    let f = Fixture::new();
    let text = "x".repeat(70 * 1024);
    f.write(SKILL, &text);
    let before = f.inspect().digest;
    f.write(SKILL, &format!("{text}y"));
    assert_ne!(f.inspect().digest, before);
}

#[test]
fn the_order_files_were_written_in_does_not_matter() {
    let files = [
        (".claude/settings.json", HOOK),
        (".claude/settings.local.json", "{}"),
        (".mcp.json", "{}"),
        (SKILL, "---\nhooks: x\n---\n"),
        (".claude/skills/a/SKILL.md", "a"),
        (".claude/commands/z.md", "z"),
        (".claude/commands/d/a.md", "a"),
        (".claude/workflows/w.js", "w"),
    ];
    let forwards = Fixture::new();
    for (rel, text) in files {
        forwards.write(rel, text);
    }
    let backwards = Fixture::new();
    for (rel, text) in files.iter().rev() {
        backwards.write(rel, text);
    }
    assert_eq!(forwards.inspect().digest, backwards.inspect().digest);
}

#[test]
fn an_empty_folder_brings_nothing() {
    let f = Fixture::new();
    let found = f.inspect();
    // An ancestor of the temp dir may have its own `.mcp.json`.
    for group in &found.groups {
        assert_eq!(f.rows(&found, &group.kind), []);
    }
    assert_eq!(found.uninspected, [""; 0]);
    assert_eq!(found.digest, f.inspect().digest);
}
