use skein_proto::rooms::{FrontEnd, Harness, LaunchMode};

use super::launch::{infer_launch, runs_its_tool, shell_argv};
use super::test_util::{harness, sv, with};

fn shell_mode(argv: &[&str]) -> LaunchMode {
    LaunchMode::Shell { argv: sv(argv) }
}

#[test]
fn inference_table() {
    let cases: Vec<(&str, Harness, Option<LaunchMode>)> = vec![
        (
            "claude tool",
            with("claude", &["claude", "--resume", "x"], None),
            None,
        ),
        (
            "claude shell",
            with("claude", &["pwsh.exe"], None),
            Some(shell_mode(&["pwsh.exe"])),
        ),
        (
            "opencode shell",
            with("opencode", &["/bin/zsh", "-l"], None),
            Some(shell_mode(&["/bin/zsh", "-l"])),
        ),
        ("byoh", with("byoh", &["pwsh.exe"], None), None),
        ("copilot", with("copilot", &["pwsh.exe"], None), None),
        ("files no cmd", harness("files"), None),
        ("claude no cmd", harness("claude"), None),
        ("claude empty cmd", with("claude", &[], None), None),
        ("claude empty argv0", with("claude", &[""], None), None),
        ("unknown kind", with("future", &["pwsh.exe"], None), None),
        (
            "explicit tool",
            Harness {
                launch: Some(LaunchMode::Tool),
                ..with("claude", &["pwsh.exe"], None)
            },
            None,
        ),
        (
            "explicit shell",
            Harness {
                launch: Some(shell_mode(&["a"])),
                ..with("claude", &["pwsh.exe"], None)
            },
            None,
        ),
    ];
    for (name, h, want) in cases {
        assert_eq!(infer_launch(&h), want, "{name}");
    }
}

#[test]
fn normal_remote_and_hermes_records_are_not_shell() {
    let remote = with(
        "remote",
        &["ssh", "-t", "--", "host", "tmux new -A -s s"],
        None,
    );
    let hermes = with("hermes", &["hermes", "--tui", "-p", "skein"], Some("s"));
    assert_eq!(infer_launch(&remote), None);
    assert_eq!(infer_launch(&hermes), None);
}

#[test]
fn shell_argv_follows_the_field_not_cmd() {
    let tool = with("claude", &["pwsh.exe"], None);
    assert_eq!(shell_argv(&tool), None);
    let explicit_tool = Harness {
        launch: Some(LaunchMode::Tool),
        ..with("claude", &["pwsh.exe"], None)
    };
    assert_eq!(shell_argv(&explicit_tool), None);
    let shell = Harness {
        launch: Some(shell_mode(&["pwsh.exe", "-NoLogo"])),
        ..with("claude", &["claude"], None)
    };
    assert_eq!(shell_argv(&shell), Some(&sv(&["pwsh.exe", "-NoLogo"])[..]));
}

#[test]
fn runs_its_tool_is_false_only_for_an_unclaimed_shell() {
    use skein_proto::rooms::ShellClaim;
    let none = with("claude", &["claude"], None);
    assert!(runs_its_tool(&none));
    let tool = Harness {
        launch: Some(LaunchMode::Tool),
        ..with("claude", &["claude"], None)
    };
    assert!(runs_its_tool(&tool));
    let shell = Harness {
        launch: Some(shell_mode(&["pwsh.exe"])),
        ..with("claude", &["claude"], None)
    };
    assert!(!runs_its_tool(&shell));
    let claimed = Harness {
        shell_claim: Some(ShellClaim {
            session_id: "s".into(),
            port: None,
        }),
        ..shell
    };
    assert!(runs_its_tool(&claimed));
}

/// Pins today's behaviour, not an endorsement: `cmd[0]` is compared to the
/// kind's program EXACTLY, so a legacy Claude record stored as `claude.exe`
/// infers shell mode and is then spawned verbatim, which is the same argv
/// the pre-#752 runner spawned. This is the comparison `resume.rs` has used
/// since #730; making it smarter is a behaviour change, not a fix.
#[test]
fn a_legacy_claude_exe_record_infers_shell_and_spawns_verbatim() {
    use super::spawn::spawn_argv;
    use crate::harness_kind::HarnessKind;

    let stored = ["claude.exe", "--resume", "x"];
    let mut h = with("claude", &stored, Some("x"));
    h.launch = infer_launch(&h);
    assert_eq!(h.launch, Some(shell_mode(&stored)));

    let out = spawn_argv(
        &h,
        HarnessKind::Claude,
        || panic!("a shell is not probed"),
        None,
        super::test_util::no_mint,
    )
    .expect("an argv");
    assert_eq!(out.cmd, sv(&stored));
}

/// #937: the same record that infers `Shell` on the PTY front end (see
/// "claude shell" in `inference_table`) infers nothing when structured.
#[test]
fn a_structured_record_infers_no_launch() {
    let structured = Harness {
        front_end: Some(FrontEnd::Structured),
        last_size: None,
        session_options: std::collections::BTreeMap::new(),
        ..with("claude", &["pwsh.exe"], None)
    };
    assert_eq!(infer_launch(&structured), None);
    let pty = with("claude", &["pwsh.exe"], None);
    assert_eq!(infer_launch(&pty), Some(shell_mode(&["pwsh.exe"])));
}
