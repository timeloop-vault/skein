//! The #758 intent commands: shell launch and claim, delete, retire,
//! repoint, harness rename and active harness.

use skein_proto::room_commands::RoomCommand as C;
use skein_proto::rooms::{DesiredRun, Harness, LaunchMode, RepoIdentity, Room};

use super::{Fixture, refusals, room_with};

fn h_of(f: &Fixture, room_id: &str, harness_id: &str) -> Harness {
    f.stored_room(room_id)
        .harnesses
        .into_iter()
        .find(|h| h.id == harness_id)
        .unwrap()
}

fn start_shell(argv: &[&str]) -> C {
    C::StartShell {
        room_id: "r1".into(),
        harness_id: "h1".into(),
        argv: argv.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn claim(session: &str, port: Option<u16>) -> C {
    C::SetShellClaim {
        room_id: "r1".into(),
        harness_id: "h1".into(),
        session_id: session.into(),
        port,
    }
}

fn archived(mut r: Room) -> Room {
    r.archived = Some(5);
    r
}

#[test]
fn start_shell_sets_the_launch_and_restarts_like_restart_harness() {
    let mut r = room_with("r1", &["h1"]);
    r.harnesses[0].desired_run = Some(DesiredRun::Stopped);
    r.harnesses[0].restart_gen = Some(2);
    r.harnesses[0].shell_claim =
        serde_json::from_value(serde_json::json!({"sessionId":"s"})).unwrap();
    let f = Fixture::with_rooms(&[r]);
    let out = f.execute("a", vec![start_shell(&["pwsh", "-NoLogo"])]);
    assert!(out.refused.is_empty());
    let h = h_of(&f, "r1", "h1");
    assert_eq!(
        h.launch,
        Some(LaunchMode::Shell {
            argv: vec!["pwsh".into(), "-NoLogo".into()]
        })
    );
    assert!(h.shell_claim.is_none());
    assert_eq!(h.restart_gen, Some(3));
    assert!(h.desired_run.is_none());
    assert_eq!(f.stored_room("r1").revision, 1);
}

#[test]
fn start_shell_refuses_empty_argv_and_unknown_targets() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let out = f.execute(
        "a",
        vec![
            start_shell(&[]),
            C::StartShell {
                room_id: "r1".into(),
                harness_id: "nope".into(),
                argv: vec!["sh".into()],
            },
            C::StartShell {
                room_id: "nope".into(),
                harness_id: "h1".into(),
                argv: vec!["sh".into()],
            },
        ],
    );
    assert_eq!(
        refusals(&out),
        [
            (0, "invalid_argv"),
            (1, "unknown_harness"),
            (2, "unknown_room")
        ]
    );
    assert_eq!(f.stored_room("r1").revision, 0);
}

#[test]
fn set_shell_claim_writes_claim_and_session_together() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.execute("a", vec![start_shell(&["sh"])]);
    let out = f.execute("a", vec![claim("s1", Some(9))]);
    assert!(out.refused.is_empty());
    let h = h_of(&f, "r1", "h1");
    let c = h.shell_claim.unwrap();
    assert_eq!((c.session_id.as_str(), c.port), ("s1", Some(9)));
    assert_eq!(h.session_id.as_deref(), Some("s1"));
}

#[test]
fn set_shell_claim_is_refused_outside_a_shell() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let out = f.execute("a", vec![claim("s1", None)]);
    assert_eq!(refusals(&out), [(0, "not_in_shell")]);
    assert!(h_of(&f, "r1", "h1").shell_claim.is_none());
}

#[test]
fn set_shell_claim_with_the_same_claim_is_no_change() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.execute("a", vec![start_shell(&["sh"]), claim("s1", None)]);
    let rev = f.stored_room("r1").revision;
    let events = f.events().len();
    let out = f.execute("a", vec![claim("s1", None)]);
    assert!(out.refused.is_empty() && out.revisions.is_empty());
    assert_eq!(f.stored_room("r1").revision, rev);
    assert_eq!(f.events().len(), events);
}

#[test]
fn release_shell_claim_keeps_the_session_and_is_idempotent() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.execute("a", vec![start_shell(&["sh"]), claim("s1", None)]);
    let release = || C::ReleaseShellClaim {
        room_id: "r1".into(),
        harness_id: "h1".into(),
    };
    f.execute("a", vec![release()]);
    let h = h_of(&f, "r1", "h1");
    assert!(h.shell_claim.is_none());
    assert_eq!(h.session_id.as_deref(), Some("s1"));
    let rev = f.stored_room("r1").revision;
    let out = f.execute("a", vec![release()]);
    assert_eq!(out.revisions.len(), 0);
    assert_eq!(f.stored_room("r1").revision, rev);
}

#[test]
fn delete_room_removes_an_archived_room_and_refuses_otherwise() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"]), archived(room_with("r2", &[]))]);
    let del = |id: &str| C::DeleteRoom { room_id: id.into() };
    let out = f.execute("a", vec![del("r1"), del("nope"), del("r2")]);
    assert_eq!(refusals(&out), [(0, "not_archived"), (1, "unknown_room")]);
    assert_eq!(f.store_ids(), ["r1"]);
    assert_eq!(f.disk_ids(), ["r1"], "removal is persisted at once");
}

#[test]
fn set_room_retired_stamps_clears_and_needs_an_archived_room() {
    let f = Fixture::with_rooms(&[room_with("r1", &[]), archived(room_with("r2", &[]))]);
    let retire = |id: &str, retired: bool| C::SetRoomRetired {
        room_id: id.into(),
        retired,
    };
    let out = f.execute("a", vec![retire("r1", true), retire("r2", true)]);
    assert_eq!(refusals(&out), [(0, "not_archived")]);
    assert!(f.stored_room("r2").retired.is_some_and(|t| t > 0));
    f.execute("a", vec![retire("r2", false)]);
    assert!(f.stored_room("r2").retired.is_none());
    let out = f.execute("a", vec![retire("r1", false)]);
    assert!(out.refused.is_empty() && out.revisions.is_empty());
}

#[test]
fn repoint_room_moves_the_room_and_the_harnesses_that_shared_its_cwd() {
    let mut r = room_with("r1", &["h1", "h2", "h3"]);
    r.cwd = Some("/old".into());
    r.repo_root = Some("/oldroot".into());
    r.harnesses[0].cwd = Some("/old".into());
    r.harnesses[1].cwd = Some("/elsewhere".into());
    let f = Fixture::with_rooms(&[r]);
    let id = RepoIdentity {
        root_commits: vec!["abc".into()],
        origin_url: None,
    };
    let out = f.execute(
        "a",
        vec![C::RepointRoom {
            room_id: "r1".into(),
            cwd: "/new".into(),
            repo_root: None,
            repo_identity: Some(id.clone()),
        }],
    );
    assert!(out.refused.is_empty());
    let r = f.stored_room("r1");
    assert_eq!(r.cwd.as_deref(), Some("/new"));
    assert_eq!(r.repo_root, None, "None clears it");
    assert_eq!(r.repo_identity, Some(id));
    assert_eq!(r.harnesses[0].cwd.as_deref(), Some("/new"));
    assert_eq!(r.harnesses[1].cwd.as_deref(), Some("/elsewhere"));
    assert_eq!(r.harnesses[2].cwd, None);
    let out = f.execute(
        "a",
        vec![C::RepointRoom {
            room_id: "nope".into(),
            cwd: "/x".into(),
            repo_root: None,
            repo_identity: None,
        }],
    );
    assert_eq!(refusals(&out), [(0, "unknown_room")]);
}

#[test]
fn rename_harness_sets_the_name_and_refuses_an_unknown_harness() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let rename = |h: &str| C::RenameHarness {
        room_id: "r1".into(),
        harness_id: h.into(),
        name: "fresh".into(),
    };
    let out = f.execute("a", vec![rename("h1"), rename("nope")]);
    assert_eq!(refusals(&out), [(1, "unknown_harness")]);
    assert_eq!(h_of(&f, "r1", "h1").name, "fresh");
}

#[test]
fn set_active_harness_switches_refuses_a_stranger_and_ignores_a_repeat() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1", "h2"]), room_with("r2", &["h3"])]);
    let set = |h: &str| C::SetActiveHarness {
        room_id: "r1".into(),
        harness_id: h.into(),
    };
    let out = f.execute("a", vec![set("h2"), set("h3")]);
    assert_eq!(refusals(&out), [(1, "unknown_harness")]);
    assert_eq!(f.stored_room("r1").active_harness_id, "h2");
    let rev = f.stored_room("r1").revision;
    let out = f.execute("a", vec![set("h2")]);
    assert_eq!(out.revisions.len(), 0);
    assert_eq!(f.stored_room("r1").revision, rev);
}

#[test]
fn set_active_harness_refuses_a_harness_that_was_closed() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1", "h2", "h3"])]);
    let close = |h: &str| C::CloseHarness {
        room_id: "r1".into(),
        harness_id: h.into(),
    };
    let set = |h: &str| C::SetActiveHarness {
        room_id: "r1".into(),
        harness_id: h.into(),
    };
    let exists = |f: &Fixture| {
        let r = f.stored_room("r1");
        r.harnesses.iter().any(|h| h.id == r.active_harness_id)
    };
    // A non-active harness closed, then switched to.
    f.execute("a", vec![set("h1")]);
    f.execute("a", vec![close("h3")]);
    let out = f.execute("a", vec![set("h3")]);
    assert_eq!(refusals(&out), [(0, "unknown_harness")]);
    assert!(exists(&f));
    // The active harness closed (the daemon moves the active one), then
    // switched back to the closed id.
    f.execute("a", vec![set("h2")]);
    f.execute("a", vec![close("h2")]);
    assert!(exists(&f));
    let out = f.execute("a", vec![set("h2")]);
    assert_eq!(refusals(&out), [(0, "unknown_harness")]);
    assert!(exists(&f));
    assert_eq!(f.stored_room("r1").active_harness_id, "h1");
}

#[test]
fn set_shell_claim_refuses_a_blank_session_id() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.execute("a", vec![start_shell(&["sh"]), claim("s1", Some(3))]);
    let before = h_of(&f, "r1", "h1");
    let rev = f.stored_room("r1").revision;
    let out = f.execute("a", vec![claim("  ", None), claim("", None)]);
    assert_eq!(
        refusals(&out),
        [(0, "invalid_session_id"), (1, "invalid_session_id")]
    );
    let after = h_of(&f, "r1", "h1");
    assert_eq!(after.session_id, before.session_id);
    assert_eq!(after.shell_claim, before.shell_claim);
    assert_eq!(f.stored_room("r1").revision, rev);
}

#[test]
fn start_shell_refuses_a_structured_harness_and_a_kind_with_no_pty() {
    let mut r = room_with("r1", &["h1", "h2"]);
    r.harnesses[0].front_end = Some(skein_proto::rooms::FrontEnd::Structured);
    r.harnesses[1].kind = "files".into();
    let f = Fixture::with_rooms(&[r]);
    let shell_for = |h: &str| C::StartShell {
        room_id: "r1".into(),
        harness_id: h.into(),
        argv: vec!["sh".into()],
    };
    let out = f.execute("a", vec![shell_for("h1"), shell_for("h2")]);
    assert_eq!(refusals(&out), [(0, "invalid_kind"), (1, "invalid_kind")]);
    assert!(h_of(&f, "r1", "h1").launch.is_none());
    assert!(h_of(&f, "r1", "h2").launch.is_none());
    assert_eq!(f.stored_room("r1").revision, 0);
}

#[test]
fn retiring_a_retired_room_keeps_the_stamp_and_changes_nothing() {
    let mut r = archived(room_with("r1", &[]));
    r.retired = Some(42);
    let f = Fixture::with_rooms(&[r]);
    let events = f.events().len();
    let out = f.execute(
        "a",
        vec![C::SetRoomRetired {
            room_id: "r1".into(),
            retired: true,
        }],
    );
    assert!(out.refused.is_empty() && out.revisions.is_empty());
    let r = f.stored_room("r1");
    assert_eq!((r.retired, r.revision), (Some(42), 0));
    assert_eq!(f.events().len(), events);
}

#[test]
fn repoint_room_returns_moved_shell_harnesses_to_their_tool() {
    let mut r = room_with("r1", &["h1", "h2"]);
    r.cwd = Some("/old".into());
    for h in &mut r.harnesses {
        h.cmd = Some(vec!["pwsh".into()]);
        h.session_id = Some("s".into());
        h.launch = Some(LaunchMode::Shell {
            argv: vec!["pwsh".into()],
        });
    }
    r.harnesses[0].cwd = Some("/old".into());
    r.harnesses[1].cwd = Some("/elsewhere".into());
    let f = Fixture::with_rooms(&[r]);
    f.execute(
        "a",
        vec![C::RepointRoom {
            room_id: "r1".into(),
            cwd: "/new".into(),
            repo_root: None,
            repo_identity: None,
        }],
    );
    let moved = h_of(&f, "r1", "h1");
    assert!(moved.launch.is_none() && moved.shell_claim.is_none());
    assert_eq!(moved.session_id.as_deref(), Some("s"));
    assert!(
        h_of(&f, "r1", "h2").launch.is_some(),
        "not moved, untouched"
    );
}
