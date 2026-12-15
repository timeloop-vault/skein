//! `launch` and `shellClaim` are daemon-owned (#758): a client put keeps the
//! stored values, a claim change is structural, and reopening a room returns
//! the harnesses to their tools.

use serde_json::json;
use skein_proto::room_commands::RoomCommand as C;
use skein_proto::room_mutations::RoomMutation as M;
use skein_proto::rooms::{Harness, LaunchMode, Room, ShellClaim};

use super::{Fixture, room_with};

fn shell(argv: &[&str]) -> LaunchMode {
    LaunchMode::Shell {
        argv: argv.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn claim(session: &str) -> ShellClaim {
    ShellClaim {
        session_id: session.into(),
        port: None,
    }
}

fn stored(f: &Fixture, room_id: &str, harness_id: &str) -> Harness {
    f.stored_room(room_id)
        .harnesses
        .into_iter()
        .find(|h| h.id == harness_id)
        .unwrap()
}

/// A room whose claude harness `h1` sits in a shell with a claim, and whose
/// `shell`-kind harness `h2` runs a shell launch.
fn shelled_room(archived: bool) -> Room {
    let mut r = room_with("r1", &["h1", "h2"]);
    r.harnesses[0].cmd = Some(vec!["pwsh".into()]);
    r.harnesses[0].session_id = Some("s1".into());
    r.harnesses[0].launch = Some(shell(&["pwsh"]));
    r.harnesses[0].shell_claim = Some(claim("s1"));
    r.harnesses[1].kind = "shell".into();
    r.harnesses[1].cmd = Some(vec!["pwsh".into()]);
    r.harnesses[1].launch = Some(shell(&["pwsh"]));
    r.archived = archived.then_some(5);
    r
}

fn put(h: Harness) -> Vec<M> {
    vec![M::PutHarness {
        room_id: "r1".into(),
        harness: h,
    }]
}

#[test]
fn a_client_put_keeps_the_stored_launch_and_claim() {
    let f = Fixture::with_rooms(&[shelled_room(false)]);
    let mut h = stored(&f, "r1", "h1");
    h.launch = None;
    h.shell_claim = None;
    h.name = "renamed".into();
    f.apply("client", put(h));
    let h = stored(&f, "r1", "h1");
    assert_eq!(h.name, "renamed");
    assert_eq!(h.launch, Some(shell(&["pwsh"])));
    assert_eq!(h.shell_claim, Some(claim("s1")));

    let mut h = stored(&f, "r1", "h1");
    h.launch = Some(shell(&["other"]));
    h.shell_claim = Some(claim("zzz"));
    f.apply("client", put(h));
    let h = stored(&f, "r1", "h1");
    assert_eq!(h.launch, Some(shell(&["pwsh"])));
    assert_eq!(h.shell_claim, Some(claim("s1")));
}

#[test]
fn a_new_harness_arrives_without_a_claim_but_keeps_its_launch() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let mut h: Harness = serde_json::from_value(json!({
        "id": "h9", "kind": "shell", "name": "h9", "status": "running",
        "model": "", "tokens": "0"
    }))
    .unwrap();
    h.launch = Some(shell(&["sh"]));
    h.shell_claim = Some(claim("s"));
    f.apply("client", put(h));
    let h = stored(&f, "r1", "h9");
    assert_eq!(h.launch, Some(shell(&["sh"])));
    assert!(h.shell_claim.is_none());
}

#[test]
fn a_claim_change_is_structural_and_written_at_once() {
    let f = Fixture::with_rooms(&[shelled_room(false)]);
    f.execute(
        "a",
        vec![C::ReleaseShellClaim {
            room_id: "r1".into(),
            harness_id: "h1".into(),
        }],
    );
    let on_disk = f.disk_room("r1").unwrap();
    assert!(
        on_disk.harnesses[0].shell_claim.is_none(),
        "no flush needed"
    );

    f.execute(
        "a",
        vec![C::SetShellClaim {
            room_id: "r1".into(),
            harness_id: "h1".into(),
            session_id: "s1".into(),
            port: Some(3),
        }],
    );
    let on_disk = f.disk_room("r1").unwrap();
    assert_eq!(
        on_disk.harnesses[0].shell_claim.as_ref().unwrap().port,
        Some(3)
    );
}

fn assert_returned_to_tool(f: &Fixture) {
    let h = stored(f, "r1", "h1");
    assert!(h.launch.is_none() && h.shell_claim.is_none());
    assert_eq!(h.cmd, Some(vec!["claude".to_owned()]));
    assert_eq!(h.session_id.as_deref(), Some("s1"), "the session stays");
    let h = stored(f, "r1", "h2");
    assert_eq!(
        h.launch,
        Some(shell(&["pwsh"])),
        "a shell kind is left alone"
    );
    assert_eq!(h.cmd, Some(vec!["pwsh".to_owned()]));
}

#[test]
fn unarchive_room_returns_tool_harnesses_to_their_tool() {
    let f = Fixture::with_rooms(&[shelled_room(true)]);
    let out = f.execute(
        "a",
        vec![C::UnarchiveRoom {
            room_id: "r1".into(),
        }],
    );
    assert!(out.refused.is_empty());
    assert!(f.stored_room("r1").archived.is_none());
    assert_returned_to_tool(&f);
    assert!(f.disk_room("r1").unwrap().harnesses[0].launch.is_none());
}

#[test]
fn a_legacy_update_room_unarchive_does_the_same() {
    let f = Fixture::with_rooms(&[shelled_room(true)]);
    let mut r = f.stored_room("r1");
    r.archived = None;
    r.harnesses.clear();
    f.apply("client", vec![M::UpdateRoom { room: r }]);
    assert!(f.stored_room("r1").archived.is_none());
    assert_returned_to_tool(&f);
}

#[test]
fn an_update_room_that_does_not_unarchive_leaves_the_shell_alone() {
    let f = Fixture::with_rooms(&[shelled_room(false)]);
    let mut r = f.stored_room("r1");
    r.task = "new task".into();
    f.apply("client", vec![M::UpdateRoom { room: r }]);
    let h = stored(&f, "r1", "h1");
    assert_eq!(h.launch, Some(shell(&["pwsh"])));
    assert_eq!(h.shell_claim, Some(claim("s1")));
}

#[test]
fn repoint_room_with_no_repo_root_clears_it() {
    let mut r = room_with("r1", &["h1"]);
    r.repo_root = Some("/root".into());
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
    assert_eq!(f.stored_room("r1").repo_root, None);
}
