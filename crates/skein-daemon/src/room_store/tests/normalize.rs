//! The load-time normalisation (#785): each rule, idempotence, and how
//! `load_with` applies and persists it.

use serde_json::json;
use skein_proto::rooms::{FrontEnd, Harness, LaunchMode, Room, ShellClaim};

use super::{Fixture, json_of, room};
use crate::room_store::normalize::{normalize_loaded, strip_legacy_opencode_args};
use crate::rooms::load_rooms;

fn sv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

fn h(id: &str, kind: &str, sid: Option<&str>, cmd: Option<&[&str]>) -> Harness {
    let mut v = json!({
        "id": id, "kind": kind, "name": id, "status": "idle", "model": "", "tokens": "0",
    });
    if let Some(cmd) = cmd {
        v["cmd"] = json!(cmd);
    }
    if let Some(s) = sid {
        v["sessionId"] = json!(s);
    }
    serde_json::from_value(v).unwrap()
}

fn shell(id: &str, kind: &str, sid: Option<&str>, claim: Option<&str>) -> Harness {
    let mut x = h(id, kind, sid, Some(&["pwsh.exe"]));
    x.launch = Some(LaunchMode::Shell {
        argv: sv(&["pwsh.exe"]),
    });
    x.shell_claim = claim.map(|c| ShellClaim {
        session_id: c.to_owned(),
        port: Some(9),
    });
    x
}

fn room_of(id: &str, archived: bool, harnesses: Vec<Harness>) -> Room {
    let mut r = room(id);
    r.archived = archived.then_some(1);
    r.harnesses = harnesses;
    r
}

fn get<'a>(rooms: &'a [Room], id: &str) -> &'a Harness {
    rooms
        .iter()
        .flat_map(|r| &r.harnesses)
        .find(|x| x.id == id)
        .unwrap()
}

fn legacy_opencode() -> Harness {
    h(
        "o",
        "opencode",
        Some("o-sid"),
        Some(&[
            "opencode",
            "--port",
            "4555",
            "--hostname",
            "127.0.0.1",
            "--continue",
            "--session",
            "o-sid",
        ]),
    )
}

#[test]
fn a_shell_mode_tool_harness_returns_to_its_tool_and_keeps_its_session() {
    let mut rooms = vec![room_of(
        "r",
        false,
        vec![
            shell("c", "claude", Some("sid"), Some("sid")),
            shell("o", "opencode", Some("sid"), None),
            shell("hm", "hermes", Some("sid"), None),
            // The legacy shape: a shell argv in `cmd`, no `launch`.
            h("legacy", "claude", Some("sid"), Some(&["pwsh.exe"])),
        ],
    )];
    assert_eq!(normalize_loaded(&mut rooms), ["r"]);
    for (id, program) in [
        ("c", "claude"),
        ("o", "opencode"),
        ("hm", "hermes"),
        ("legacy", "claude"),
    ] {
        let x = get(&rooms, id);
        assert_eq!(x.cmd, Some(sv(&[program])), "{id}");
        assert_eq!((x.launch.clone(), x.shell_claim.clone()), (None, None));
        assert_eq!(x.session_id.as_deref(), Some("sid"), "{id}");
    }
}

#[test]
fn a_claim_on_a_record_not_in_shell_mode_is_cleared() {
    let mut tool = h("c", "claude", Some("s"), Some(&["claude"]));
    tool.shell_claim = Some(ShellClaim {
        session_id: "s".into(),
        port: None,
    });
    let mut rooms = vec![room_of("r", false, vec![tool])];
    assert_eq!(normalize_loaded(&mut rooms), ["r"]);
    let c = get(&rooms, "c");
    assert_eq!(c.shell_claim, None);
    assert_eq!(c.cmd, Some(sv(&["claude"])));
    assert_eq!(c.session_id.as_deref(), Some("s"));
}

#[test]
fn a_structured_claude_harness_is_left_alone_whatever_its_cmd_holds() {
    let structured = |id: &str, cmd: &[&str]| {
        let mut x = h(id, "claude", Some("s"), Some(cmd));
        x.front_end = Some(FrontEnd::Structured);
        x
    };
    let rooms = vec![room_of(
        "r",
        false,
        vec![
            structured("plain", &["claude", "--session-id", "s"]),
            // Not the kind's program: a PTY record would read as a shell.
            structured("odd", &["pwsh.exe"]),
        ],
    )];
    let mut after = rooms.clone();
    assert_eq!(normalize_loaded(&mut after), Vec::<String>::new());
    assert_eq!(json_of(&after), json_of(&rooms));
    assert!(get(&after, "odd").launch.is_none());
}

#[test]
fn a_hermes_claim_on_a_tool_mode_record_is_cleared() {
    // The old boot pass only settled claude and opencode claims; hermes too now.
    let mut hermes = h("hm", "hermes", Some("s"), Some(&["hermes"]));
    hermes.shell_claim = Some(ShellClaim {
        session_id: "s".into(),
        port: None,
    });
    let mut rooms = vec![room_of("r", false, vec![hermes])];
    assert_eq!(normalize_loaded(&mut rooms), ["r"]);
    assert_eq!(get(&rooms, "hm").shell_claim, None);
    assert_eq!(get(&rooms, "hm").cmd, Some(sv(&["hermes"])));
}

#[test]
fn legacy_opencode_args_are_stripped_in_tool_mode_archived_rooms_too() {
    let mut rooms = vec![room_of("r", true, vec![legacy_opencode()])];
    assert_eq!(normalize_loaded(&mut rooms), ["r"]);
    let o = get(&rooms, "o");
    assert_eq!(o.cmd, Some(sv(&["opencode", "--session", "o-sid"])));
    assert_eq!(o.session_id.as_deref(), Some("o-sid"));
}

#[test]
fn other_kinds_and_other_claude_cmds_are_untouched() {
    let mut claude = h(
        "c",
        "claude",
        Some("c"),
        Some(&["claude", "--session-id", "c"]),
    );
    claude.cmd = Some(sv(&["claude", "--continue", "--port", "5"]));
    let rooms = vec![room_of(
        "r",
        false,
        vec![
            claude,
            shell("byoh", "byoh", Some("keep"), None),
            shell("rem", "remote", None, None),
            shell("gh", "copilot", None, None),
            h("files", "files", None, Some(&["files"])),
        ],
    )];
    let mut after = rooms.clone();
    assert_eq!(normalize_loaded(&mut after), Vec::<String>::new());
    assert_eq!(json_of(&after), json_of(&rooms));
}

#[test]
fn a_harness_with_no_cmd_is_skipped() {
    let mut no_cmd = h("c", "claude", Some("s"), None);
    no_cmd.launch = Some(LaunchMode::Shell {
        argv: sv(&["pwsh.exe"]),
    });
    no_cmd.shell_claim = Some(ShellClaim {
        session_id: "s".into(),
        port: None,
    });
    let rooms = vec![room_of("r", false, vec![no_cmd])];
    let mut after = rooms.clone();
    assert_eq!(normalize_loaded(&mut after), Vec::<String>::new());
    assert_eq!(json_of(&after), json_of(&rooms));
}

#[test]
fn normalising_twice_changes_nothing_more_and_only_changed_rooms_are_named() {
    let mut rooms = vec![
        room_of("dirty", false, vec![shell("c", "claude", Some("s"), None)]),
        room_of(
            "clean",
            false,
            vec![h("c2", "claude", None, Some(&["claude"]))],
        ),
        room_of("old", true, vec![legacy_opencode()]),
    ];
    assert_eq!(normalize_loaded(&mut rooms), ["dirty", "old"]);
    let once = json_of(&rooms);
    assert_eq!(normalize_loaded(&mut rooms), Vec::<String>::new());
    assert_eq!(json_of(&rooms), once);
}

#[test]
fn the_first_load_normalises_stores_persists_and_emits_nothing() {
    let f = Fixture::unfilled();
    f.db.write_room_rows(
        &[
            room_of(
                "r1",
                false,
                vec![shell("c", "claude", Some("s"), Some("s"))],
            ),
            room_of("r2", true, vec![legacy_opencode()]),
            room_of("r3", false, vec![h("t", "claude", None, Some(&["claude"]))]),
        ],
        &[],
        None,
    )
    .unwrap();

    let out = load_rooms(&f.db, &f.store).unwrap();
    for rooms in [out.rooms.clone(), f.store.rooms()] {
        assert_eq!(get(&rooms, "c").cmd, Some(sv(&["claude"])));
        assert_eq!(get(&rooms, "c").launch, None);
        assert_eq!(get(&rooms, "c").shell_claim, None);
        assert_eq!(
            get(&rooms, "o").cmd,
            Some(sv(&["opencode", "--session", "o-sid"]))
        );
    }
    // Written at once, not left to the debounce (which cannot fire here).
    let reread = f.db.load_all().unwrap().rooms;
    assert_eq!(json_of(&reread), json_of(&out.rooms));
    // No client has a baseline yet, so there is nothing to tell and no bump.
    assert!(f.events().is_empty());
    assert!(out.rooms.iter().all(|r| r.revision == 0));
}

#[test]
fn a_later_load_in_the_same_process_does_not_normalise_again() {
    let f = Fixture::unfilled();
    f.db.write_room_rows(&[room_of("r1", false, vec![])], &[], None)
        .unwrap();
    load_rooms(&f.db, &f.store).unwrap();

    // A shell the user started after the fill (StartShell) is stored as such.
    let started = vec![room_of(
        "r1",
        false,
        vec![shell("c", "claude", Some("s"), Some("s"))],
    )];
    f.db.write_room_rows(&started, &[], None).unwrap();
    let again = load_rooms(&f.db, &f.store).unwrap();
    assert!(get(&again.rooms, "c").launch.is_some());
    assert!(get(&f.store.rooms(), "c").shell_claim.is_some());
    assert!(get(&f.db.load_all().unwrap().rooms, "c").launch.is_some());
}

#[test]
fn strip_legacy_opencode_args_table() {
    let cases: &[(&[&str], Option<&[&str]>)] = &[
        (&["opencode"], None),
        (&["opencode", "--session", "s"], None),
        (&["opencode", "--port", "4555"], Some(&["opencode"])),
        (&["opencode", "--port=4555"], Some(&["opencode"])),
        (
            &["opencode", "--hostname", "127.0.0.1"],
            Some(&["opencode"]),
        ),
        (&["opencode", "--hostname=0.0.0.0"], Some(&["opencode"])),
        (&["opencode", "--continue"], Some(&["opencode"])),
        (
            &[
                "opencode",
                "--port",
                "4555",
                "--hostname",
                "127.0.0.1",
                "--continue",
            ],
            Some(&["opencode"]),
        ),
        (
            &[
                "opencode",
                "--agent",
                "build",
                "--port",
                "7",
                "--session",
                "s1",
                "--hostname=h",
            ],
            Some(&["opencode", "--agent", "build", "--session", "s1"]),
        ),
        // A dangling flag, or one followed by another flag, takes no value.
        (&["opencode", "--port"], Some(&["opencode"])),
        (
            &["opencode", "--port", "--session", "s"],
            Some(&["opencode", "--session", "s"]),
        ),
        // The program is never stripped; a similar flag is kept.
        (&["--continue"], None),
        (&["opencode", "--portal", "x"], None),
    ];
    for (cmd, want) in cases {
        let got = strip_legacy_opencode_args(&sv(cmd));
        assert_eq!(got, want.map(sv), "{cmd:?}");
    }
}
