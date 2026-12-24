//! Frontmatter of skills, commands and agents.

use std::fs;

use skein_proto::folder_trust::BringsKind;

use super::super::Inspection;
use super::{Fixture, row, shown, write};

const ALL: &str = "---\nname: x\nhooks:\n  Stop: []\nallowed-tools: Read, Bash\n\
                   mcpServers:\n  - s\npermissionMode: acceptEdits\n---\nbody\n";

#[test]
fn skills_nested_commands_and_agents_report_the_four_keys() {
    for (file, kind, name) in [
        (".claude/skills/deploy/SKILL.md", "skill", "deploy"),
        (".claude/commands/a/b/go.md", "command", "a/b/go"),
        (".claude/agents/team/bot.MD", "agent", "team/bot"),
    ] {
        let f = Fixture::new();
        f.write(file, ALL);
        let found = f.inspect();
        let one = |group: &BringsKind, label: &str, detail| {
            assert_eq!(
                f.rows(&found, group),
                [row(&format!("{label} {kind} {name}"), detail, file)],
                "{file}"
            );
        };
        one(&BringsKind::Hooks, "hooks in", None);
        one(&BringsKind::McpServers, "servers in", None);
        one(
            &BringsKind::PreApproved,
            "allowed tools in",
            Some("Read, Bash"),
        );
        one(
            &BringsKind::Other,
            "permission mode in",
            Some("acceptEdits"),
        );
    }
}

/// The labels of the hooks found in one command file with `text`.
fn hooks_in(text: &str) -> Vec<String> {
    let f = Fixture::new();
    f.write(".claude/commands/c.md", text);
    let found = f.inspect();
    f.rows(&found, &BringsKind::Hooks)
        .into_iter()
        .map(|r| r.0)
        .collect()
}

#[test]
fn how_a_frontmatter_block_is_recognised() {
    for (text, reported) in [
        ("hooks: x\n", false),
        ("\n---\nhooks: x\n---\n", false),
        ("---\nname: x\n---\nhooks: x\n", false),
        ("---\n---\nhooks: x\n", false),
        ("---\nname: x\n...\nhooks: x\n", false),
        ("---\n# hooks: x\n---\n", false),
        ("---\nmeta:\n  hooks: x\n---\n", false),
        ("--- \nhooks: x\n--- \n", true),
        ("---\r\nhooks: x\r\n---\r\n", true),
        ("\u{feff}---\nhooks: x\n---\n", true),
        ("---\n\"hooks\": x\n---\n", true),
        ("---\n  name: x\n  hooks: y\n---\n", true),
        ("---\nname: x\nhooks: y\n", true),
    ] {
        assert_eq!(!hooks_in(text).is_empty(), reported, "{text:?}");
    }
}

#[test]
fn a_flow_mapping_is_said_not_to_be_understood() {
    let f = Fixture::new();
    f.write(".claude/commands/c.md", "---\n{hooks: x}\n---\n");
    assert_eq!(
        f.inspect().uninspected,
        [".claude/commands/c.md: frontmatter not understood"]
    );
}

#[test]
fn a_long_file_is_read_in_part() {
    let f = Fixture::new();
    let filler = "x\n".repeat(40 * 1024);
    f.write(
        ".claude/commands/closed.md",
        &format!("---\nhooks: x\n---\n{filler}"),
    );
    f.write(
        ".claude/commands/open.md",
        &format!("---\nhooks: x\n{filler}"),
    );
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Hooks).len(), 2);
    assert_eq!(
        found.uninspected,
        [".claude/commands/open.md: frontmatter too long"]
    );
}

#[test]
fn a_fourth_level_is_listed_not_read() {
    let f = Fixture::new();
    f.write(".claude/agents/a/b/c/deep.md", ALL);
    let found = f.inspect();
    assert_eq!(f.rows(&found, &BringsKind::Hooks), []);
    assert_eq!(found.uninspected, [".claude/agents/a/b/c: nested too deep"]);
}

#[test]
fn ancestors_are_read_up_to_the_repository_root_only() {
    let f = Fixture::new();
    let repo = f.root.join("repo");
    let cwd = repo.join("a/b");
    fs::create_dir_all(&cwd).unwrap();
    let command = ".claude/commands/c.md";
    for dir in [&f.root, &repo, &repo.join("a")] {
        write(&dir.join(command), "---\nhooks: x\n---\n");
    }
    let found = f.inspect_at(&cwd, Some(&repo), None);
    let sources = |found: &Inspection| -> Vec<String> {
        f.rows(found, &BringsKind::Hooks)
            .into_iter()
            .map(|r| r.2)
            .collect()
    };
    assert_eq!(
        sources(&found),
        [
            shown(&repo.join(command)),
            shown(&repo.join("a").join(command))
        ]
    );

    // Outside a repository, or with an unrelated root, only the folder itself.
    for root in [None, Some(f.work.as_path())] {
        let found = f.inspect_at(&cwd, root, None);
        assert_eq!(sources(&found), [""; 0], "{root:?}");
    }
}

#[test]
fn a_skill_plugin_is_a_plugin() {
    let f = Fixture::new();
    f.write(".claude/skills/s/.claude-plugin/plugin.json", "{}");
    f.write(".claude/skills/loose.md", ALL);
    let found = f.inspect();
    assert_eq!(
        f.rows(&found, &BringsKind::Plugins),
        [row(
            "plugin in skill s",
            None,
            ".claude/skills/s/.claude-plugin/plugin.json"
        )]
    );
    assert_eq!(f.rows(&found, &BringsKind::Hooks), []);
}

#[test]
fn files_reported_by_presence() {
    let f = Fixture::new();
    f.write(".claude/workflows/w.js", "x");
    f.write(".claude/workflows/notes.txt", "x");
    f.write(".claude/scheduled_tasks.json", "[]");
    f.write(".claude/loop.md", "go");
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::Other),
        [
            row("loop.md", None, ".claude/loop.md"),
            row("scheduled_tasks.json", None, ".claude/scheduled_tasks.json"),
            row("workflow w.js", None, ".claude/workflows/w.js"),
        ]
    );
}
