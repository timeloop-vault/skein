//! Records written by older Skein versions, through the real load path
//! (#785): the old-shaped rows go into sqlite, the first rooms load
//! normalises them into the store, and the spawn is derived from the STORED
//! record. Each test asserts the argv that would be spawned and the record
//! the store holds after the load.

use skein_proto::room_commands::RoomCommand;
use skein_proto::rooms::{LaunchMode, RemoteSpec, ShellClaim};

use super::*;

const SID: &str = "7f3c0a52-0000-4000-8000-000000000785";
const PORT: u16 = 4777;

fn sv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

/// A cold daemon whose sqlite holds `rooms`, loaded the way skeind loads at
/// start: through the daemon's own `RoomsLoader`. Every session exists; the
/// port picker answers [`PORT`].
fn cold(rooms: &[Room]) -> Fx {
    let fx = Fx::new().restarted();
    fx.daemon.db.write_room_rows(rooms, &[], None).unwrap();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
    fx.runner().set_port_picker(Arc::new(|| Ok(PORT)));
    load(&fx);
    fx
}

fn load(fx: &Fx) {
    fx.daemon
        .rooms_loader
        .load_rooms(&fx.daemon.db, &fx.daemon.rooms)
        .unwrap();
}

fn stored(fx: &Fx, room_id: &str, id: &str) -> Harness {
    fx.daemon.rooms.harness_record(room_id, id).unwrap()
}

fn json_of(h: &Harness) -> Value {
    serde_json::to_value(h).unwrap()
}

/// Spawn `id` of room `room_id` and return the argv derived for it.
fn spawn(fx: &Fx, room_id: &str, id: &str) -> Vec<String> {
    let before = fx.runner().spawned_argv().len();
    fx.runner()
        .ensure_running(
            &EnsureRequest {
                room_id: room_id.to_owned(),
                harness_id: id.to_owned(),
                rows: 24,
                cols: 80,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch: None,
                run_shell: None,
                initiator: skein_proto::harness_started::StartInitiator::View,
            },
            None,
        )
        .unwrap();
    let all = fx.runner().spawned_argv();
    assert_eq!(all.len(), before + 1, "one spawn: {all:?}");
    all.last().unwrap().clone()
}

fn claim(session: &str) -> ShellClaim {
    ShellClaim {
        session_id: session.to_owned(),
        port: None,
    }
}

fn in_shell_mode(mut h: Harness, argv: &[&str]) -> Harness {
    h.launch = Some(LaunchMode::Shell { argv: sv(argv) });
    h
}

/// A room folder that exists. The rooms are written before the fixture's own
/// `work` dir is in reach, so they use the system temp dir.
fn cwd() -> std::path::PathBuf {
    std::env::temp_dir()
}

fn rooms_of(h: Harness) -> Vec<Room> {
    vec![room("r1", &cwd(), vec![h])]
}

fn single(h: Harness) -> Fx {
    cold(&rooms_of(h))
}

#[test]
fn a_claude_record_with_no_launch_and_a_tool_cmd_resumes_and_is_left_alone() {
    // Pre-#752: no `launch`, the tool's own argv stored.
    let h = harness(
        "h1",
        "claude",
        Some(sv(&["claude", "--session-id", SID])),
        Some(SID),
    );
    let before = json_of(&h);
    let fx = single(h);
    assert_eq!(json_of(&stored(&fx, "r1", "h1")), before);
    assert_eq!(spawn(&fx, "r1", "h1"), sv(&["claude", "--resume", SID]));
    assert_eq!(stored(&fx, "r1", "h1").session_id.as_deref(), Some(SID));
}

#[test]
fn a_claude_record_with_no_launch_and_a_shell_cmd_goes_back_to_the_tool() {
    // Pre-#752: the shell argv itself was stored in `cmd`.
    for shell in [&["pwsh.exe"][..], &["bash"][..]] {
        let fx = single(harness("h1", "claude", Some(sv(shell)), Some(SID)));
        let h = stored(&fx, "r1", "h1");
        assert_eq!(h.cmd, Some(sv(&["claude"])), "{shell:?}");
        assert_eq!(h.launch, None);
        assert_eq!(h.shell_claim, None);
        assert_eq!(h.session_id.as_deref(), Some(SID), "the id is kept");
        assert_eq!(spawn(&fx, "r1", "h1"), sv(&["claude", "--resume", SID]));
    }
}

#[test]
fn a_legacy_opencode_cmd_loses_port_hostname_and_continue_and_spawns_on_the_picked_port() {
    let mut h = harness(
        "h1",
        "opencode",
        Some(sv(&[
            "opencode",
            "--port",
            "4096",
            "--hostname",
            "127.0.0.1",
            "--continue",
            "--session",
            "ses_x",
            "--agent",
            "build",
        ])),
        Some("ses_x"),
    );
    h.agent = Some("build".to_owned());
    let fx = single(h);
    fx.runner()
        .set_agent_lister(Arc::new(|_, _| crate::agents::AgentListDto {
            agents: vec![],
            degraded: Some("test".to_owned()),
            unsupported: false,
        }));
    let h = stored(&fx, "r1", "h1");
    assert_eq!(
        h.cmd,
        Some(sv(&["opencode", "--session", "ses_x", "--agent", "build"]))
    );
    assert_eq!(h.session_id.as_deref(), Some("ses_x"));

    let argv = spawn(&fx, "r1", "h1");
    assert_eq!(
        argv,
        sv(&[
            "opencode",
            "--port",
            "4777",
            "--hostname",
            "127.0.0.1",
            "--session",
            "ses_x",
            "--agent",
            "build"
        ])
    );
    assert!(!argv.iter().any(|a| a == "4096" || a == "--continue"));
}

#[test]
fn a_claude_shell_mode_record_with_a_live_claim_resumes_the_tool() {
    let mut h = in_shell_mode(
        harness("h1", "claude", Some(sv(&["pwsh.exe"])), Some(SID)),
        &["pwsh.exe"],
    );
    h.shell_claim = Some(claim(SID));
    let fx = single(h);
    let h = stored(&fx, "r1", "h1");
    assert_eq!((h.launch.clone(), h.shell_claim.clone()), (None, None));
    assert_eq!(h.cmd, Some(sv(&["claude"])));
    assert_eq!(h.session_id.as_deref(), Some(SID));
    assert_eq!(spawn(&fx, "r1", "h1"), sv(&["claude", "--resume", SID]));
}

#[test]
fn a_claude_shell_mode_record_with_a_dead_claim_spawns_the_tool_and_keeps_its_id() {
    let other = "other-session-id";
    // A claim for another session, and a claim whose session the probe no
    // longer finds: both end the same way, since the shell died with skeind.
    for (claimed, exists) in [(other, true), (SID, false)] {
        let mut h = in_shell_mode(
            harness("h1", "claude", Some(sv(&["pwsh.exe"])), Some(SID)),
            &["pwsh.exe"],
        );
        h.shell_claim = Some(claim(claimed));
        let fx = single(h);
        let h = stored(&fx, "r1", "h1");
        assert_eq!((h.launch.clone(), h.shell_claim.clone()), (None, None));
        assert_eq!(h.session_id.as_deref(), Some(SID), "the load keeps the id");
        fx.runner().set_session_probe(Arc::new(move |_| Ok(exists)));
        let argv = spawn(&fx, "r1", "h1");
        let flag = if exists { "--resume" } else { "--session-id" };
        assert_eq!(argv, sv(&["claude", flag, SID]), "claim {claimed}");
        assert_ne!(argv, sv(&["pwsh.exe"]));
    }
}

#[test]
fn opencode_and_hermes_left_in_shell_mode_with_no_claim_spawn_their_tool() {
    // #745: a non-running harness in shell mode returns to its tool.
    let rooms = vec![room(
        "r1",
        &cwd(),
        vec![
            in_shell_mode(
                harness("o", "opencode", Some(sv(&["pwsh.exe"])), None),
                &["pwsh.exe"],
            ),
            in_shell_mode(
                harness("hm", "hermes", Some(sv(&["pwsh.exe"])), None),
                &["pwsh.exe"],
            ),
        ],
    )];
    let fx = cold(&rooms);
    for (id, program) in [("o", "opencode"), ("hm", "hermes")] {
        let h = stored(&fx, "r1", id);
        assert_eq!(h.cmd, Some(sv(&[program])), "{id}");
        assert_eq!((h.launch.clone(), h.shell_claim.clone()), (None, None));
    }
    assert_eq!(
        spawn(&fx, "r1", "o"),
        sv(&["opencode", "--port", "4777", "--hostname", "127.0.0.1"])
    );
    assert_eq!(
        spawn(&fx, "r1", "hm").first().map(String::as_str),
        Some("hermes")
    );
}

#[test]
fn a_claim_on_a_record_not_in_shell_mode_is_cleared_and_the_tool_spawns() {
    let mut h = harness("h1", "claude", Some(sv(&["claude"])), Some(SID));
    h.shell_claim = Some(claim(SID));
    let fx = single(h);
    let h = stored(&fx, "r1", "h1");
    assert_eq!(h.shell_claim, None);
    assert_eq!(
        (h.launch.clone(), h.cmd.clone()),
        (None, Some(sv(&["claude"])))
    );
    assert_eq!(spawn(&fx, "r1", "h1"), sv(&["claude", "--resume", SID]));
}

#[test]
fn a_plain_shell_kind_and_a_remote_record_are_untouched_and_spawn_their_stored_argv() {
    let spec = RemoteSpec {
        host: "devbox".to_owned(),
        tool: "claude".to_owned(),
        session: "skein-r1".to_owned(),
        dir: None,
    };
    let mut remote = harness("rem", "remote", Some(sv(&["ssh", "stale"])), None);
    remote.remote = Some(spec.clone());
    let shell = harness("sh", "byoh", Some(sv(&["bash", "-l"])), None);
    let (shell_before, remote_before) = (json_of(&shell), json_of(&remote));
    let fx = cold(&[room("r1", &cwd(), vec![shell, remote])]);

    assert_eq!(json_of(&stored(&fx, "r1", "sh")), shell_before);
    assert_eq!(json_of(&stored(&fx, "r1", "rem")), remote_before);
    assert_eq!(spawn(&fx, "r1", "sh"), sv(&["bash", "-l"]));
    assert_eq!(
        spawn(&fx, "r1", "rem"),
        crate::harness_argv::remote_argv(&spec).unwrap()
    );
}

#[test]
fn an_archived_rooms_shell_mode_claude_harness_is_normalised_by_the_load_too() {
    let mut h = in_shell_mode(
        harness("h1", "claude", Some(sv(&["pwsh.exe"])), Some(SID)),
        &["pwsh.exe"],
    );
    h.shell_claim = Some(claim(SID));
    let mut r = room("r1", &cwd(), vec![h]);
    r.archived = Some(1);
    let fx = cold(&[r]);
    let h = stored(&fx, "r1", "h1");
    assert_eq!(h.cmd, Some(sv(&["claude"])));
    assert_eq!((h.launch.clone(), h.shell_claim.clone()), (None, None));
    assert_eq!(h.session_id.as_deref(), Some(SID));
}

#[test]
fn a_reload_does_not_undo_a_shell_started_in_this_process() {
    // Covers what `room_store::tests::normalize::a_later_load_in_the_same_
    // process_does_not_normalise_again` does with hand-written rows, through
    // the StartShell command instead.
    let fx = single(harness("h1", "claude", Some(sv(&["claude"])), Some(SID)));
    let out = fx
        .daemon
        .rooms
        .execute(
            "test",
            vec![RoomCommand::StartShell {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                argv: shell_cmd(),
            }],
        )
        .unwrap();
    assert!(out.refused.is_empty(), "{:?}", out.refused);

    load(&fx);
    let h = stored(&fx, "r1", "h1");
    assert_eq!(h.launch, Some(LaunchMode::Shell { argv: shell_cmd() }));
    assert_eq!(h.session_id.as_deref(), Some(SID));
    assert_eq!(spawn(&fx, "r1", "h1"), shell_cmd());
}
