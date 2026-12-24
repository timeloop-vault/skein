//! Daemon-owned harness fields (#755): `edit_harness(es)` writes them in
//! place, and a client command cannot change them (the owned keys a patch
//! refuses are in `patches.rs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use skein_proto::room_commands::RoomCommand as C;
use skein_proto::room_mutations::RoomChange;
use skein_proto::rooms::{FrontEnd, Harness, OpencodeVersion};

use super::{Fixture, harness, room, room_with};

const ERR_NOT_READY: &str = "not ready";

fn version(major: u32) -> OpencodeVersion {
    OpencodeVersion {
        major,
        version: format!("{major}.0.0"),
    }
}

fn rename(room_id: &str, harness_id: &str, name: &str) -> C {
    C::RenameHarness {
        room_id: room_id.into(),
        harness_id: harness_id.into(),
        name: name.into(),
    }
}

fn add(room_id: &str, harness: Harness) -> Vec<C> {
    vec![C::AddHarness {
        room_id: room_id.into(),
        harness,
        activate: false,
    }]
}

fn stored(f: &Fixture, room_id: &str, harness_id: &str) -> Harness {
    f.store
        .rooms()
        .into_iter()
        .find(|r| r.id == room_id)
        .unwrap()
        .harnesses
        .into_iter()
        .find(|h| h.id == harness_id)
        .unwrap()
}

fn set_session(h: &mut Harness) {
    h.session_id = Some("s1".into());
}

#[test]
fn daemon_edit_then_client_command_keeps_daemon_fields() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    assert_eq!(stored(&f, "r1", "h1").session_id, None);

    let changed = f
        .store
        .edit_harness("daemon", "r1", "h1", |h| {
            h.session_id = Some("s1".into());
            h.opencode_version = Some(version(1));
        })
        .unwrap();
    assert!(changed);

    f.execute("client", vec![rename("r1", "h1", "renamed")]);

    let h = stored(&f, "r1", "h1");
    assert_eq!(h.name, "renamed");
    assert_eq!(h.session_id.as_deref(), Some("s1"));
    assert_eq!(h.opencode_version, Some(version(1)));
}

#[test]
fn client_command_then_daemon_edit_keeps_both() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.execute(
        "client",
        vec![
            rename("r1", "h1", "renamed"),
            C::SetHarnessAgent {
                room_id: "r1".into(),
                harness_id: "h1".into(),
                agent: Some("planner".into()),
            },
        ],
    );

    assert!(
        f.store
            .edit_harness("daemon", "r1", "h1", set_session)
            .unwrap()
    );

    let h = stored(&f, "r1", "h1");
    assert_eq!(h.name, "renamed");
    assert_eq!(h.agent.as_deref(), Some("planner"));
    assert_eq!(h.session_id.as_deref(), Some("s1"));
}

#[test]
fn new_harness_and_new_room_keep_the_session_they_carry() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);

    let mut h2 = harness("h2");
    h2.session_id = Some("s2".into());
    h2.opencode_version = Some(version(3));
    f.execute("client", add("r1", h2));
    let h2 = stored(&f, "r1", "h2");
    assert_eq!(h2.session_id.as_deref(), Some("s2"));
    assert_eq!(h2.opencode_version, Some(version(3)));

    let mut r2 = room_with("r2", &["h3"]);
    r2.harnesses[0].session_id = Some("s3".into());
    r2.harnesses[0].opencode_version = Some(version(4));
    f.execute("client", vec![C::CreateRoom { room: r2 }]);
    let h3 = stored(&f, "r2", "h3");
    assert_eq!(h3.session_id.as_deref(), Some("s3"));
    assert_eq!(h3.opencode_version, Some(version(4)));
}

#[test]
fn edit_emits_one_event_with_the_origin_and_edited_room() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"]), room_with("r2", &["h2"])]);
    assert!(
        f.store
            .edit_harness("daemon", "r1", "h1", set_session)
            .unwrap()
    );

    let evs = f.events();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].origin, "daemon");
    assert_eq!(evs[0].changes.len(), 1);
    match &evs[0].changes[0] {
        RoomChange::RoomPut { room } => {
            assert_eq!(room.id, "r1");
            assert_eq!(room.harnesses[0].session_id.as_deref(), Some("s1"));
        }
        other => panic!("expected RoomPut, got {other:?}"),
    }
}

#[test]
fn unknown_targets_and_no_op_edits_return_false_and_emit_nothing() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let ran = AtomicUsize::new(0);

    assert!(
        !f.store
            .edit_harness("d", "nope", "h1", |_| {
                ran.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap()
    );
    assert!(
        !f.store
            .edit_harness("d", "r1", "nope", |_| {
                ran.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap()
    );
    assert_eq!(ran.load(Ordering::SeqCst), 0, "closure never ran");
    assert!(!f.store.edit_harness("d", "r1", "h1", |_| {}).unwrap());
    assert!(
        !f.store
            .edit_harness("d", "r1", "h1", |h| h.name = "h1".into())
            .unwrap(),
        "writing the same value is a no-op"
    );
    assert!(f.events().is_empty());
}

#[test]
fn session_id_edit_is_on_disk_without_a_flush() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.store.edit_harness("d", "r1", "h1", set_session).unwrap();
    let on_disk = f.disk_room("r1").unwrap();
    assert_eq!(on_disk.harnesses[0].session_id.as_deref(), Some("s1"));
}

#[test]
fn non_structural_edit_waits_for_flush() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    assert!(
        f.store
            .edit_harness("d", "r1", "h1", |h| h.tokens = "99".into())
            .unwrap()
    );
    assert_eq!(f.disk_room("r1").unwrap().harnesses[0].tokens, "0");
    f.store.flush().unwrap();
    assert_eq!(f.disk_room("r1").unwrap().harnesses[0].tokens, "99");
}

#[test]
fn observers_run_after_a_change_and_not_after_a_no_op() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&runs);
    f.store.observe(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    });

    f.store.edit_harness("d", "r1", "h1", |_| {}).unwrap();
    f.store.edit_harnesses("d", |_, _| {}).unwrap();
    assert_eq!(runs.load(Ordering::SeqCst), 0);

    f.store.edit_harness("d", "r1", "h1", set_session).unwrap();
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    f.store
        .edit_harnesses("d", |_, h| h.tokens = "5".into())
        .unwrap();
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn edit_harnesses_visits_all_and_batches_rooms_into_one_event() {
    let f = Fixture::with_rooms(&[
        room_with("r1", &["h1", "h2"]),
        room_with("r2", &["h3"]),
        room("r3"),
    ]);
    let mut visited = Vec::new();
    let n = f
        .store
        .edit_harnesses("daemon", |room_id, h| {
            visited.push(format!("{room_id}/{}", h.id));
            if h.id != "h2" {
                h.session_id = Some(format!("s-{}", h.id));
            }
        })
        .unwrap();
    assert_eq!(visited, ["r1/h1", "r1/h2", "r2/h3"]);
    assert_eq!(n, 2, "h2 was left alone");

    let (origin, changes) = f.only_event();
    assert_eq!(origin, "daemon");
    assert_eq!(changes, ["put:r1", "put:r2"]);
    assert_eq!(stored(&f, "r1", "h1").session_id.as_deref(), Some("s-h1"));
    assert_eq!(stored(&f, "r1", "h2").session_id, None);
    assert_eq!(stored(&f, "r2", "h3").session_id.as_deref(), Some("s-h3"));
}

#[test]
fn edits_before_a_load_are_refused() {
    let f = Fixture::unfilled();
    let err = f
        .store
        .edit_harness("d", "r1", "h1", set_session)
        .unwrap_err();
    assert!(err.contains(ERR_NOT_READY), "{err}");
    let err = f.store.edit_harnesses("d", |_, _| {}).unwrap_err();
    assert!(err.contains(ERR_NOT_READY), "{err}");
    assert!(f.events().is_empty());
}

/// The id is the record's identity; an edit cannot rename it. Test builds
/// trip the `debug_assert`; release builds restore the id (not covered here).
#[test]
#[should_panic(expected = "edit must not change the harness id")]
fn edit_that_changes_the_id_is_refused() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let _ = f
        .store
        .edit_harness("d", "r1", "h1", |h| h.id = "renamed".into());
}

#[test]
fn a_new_harness_and_a_new_room_start_without_a_front_end() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);

    let mut fresh = harness("h2");
    fresh.front_end = Some(FrontEnd::Structured);
    f.execute("client", add("r1", fresh));
    assert_eq!(stored(&f, "r1", "h2").front_end, None);

    let mut r2 = room_with("r2", &["h3"]);
    r2.harnesses[0].front_end = Some(FrontEnd::Structured);
    f.execute("client", vec![C::CreateRoom { room: r2 }]);
    assert_eq!(stored(&f, "r2", "h3").front_end, None);
}

#[test]
fn a_client_command_keeps_the_stored_last_size_and_a_new_record_starts_without_one() {
    use skein_proto::rooms::TermSize;
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let size = TermSize {
        rows: 40,
        cols: 120,
    };
    f.store
        .edit_harness("daemon", "r1", "h1", |h| h.last_size = Some(size))
        .unwrap();

    f.execute("client", vec![rename("r1", "h1", "renamed")]);
    let h = stored(&f, "r1", "h1");
    assert_eq!((h.name.as_str(), h.last_size), ("renamed", Some(size)));

    let mut born = harness("h2");
    born.last_size = Some(TermSize { rows: 9, cols: 9 });
    f.execute("client", add("r1", born));
    assert_eq!(stored(&f, "r1", "h2").last_size, None);

    let mut r2 = room_with("r2", &["h3"]);
    r2.harnesses[0].last_size = Some(TermSize { rows: 9, cols: 9 });
    f.execute("client", vec![C::CreateRoom { room: r2 }]);
    assert_eq!(stored(&f, "r2", "h3").last_size, None);
}

#[test]
fn a_client_command_keeps_the_stored_session_options_and_a_new_record_starts_without_any() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let options = std::collections::BTreeMap::from([("model".to_string(), "x".to_string())]);
    f.store
        .edit_harness("daemon", "r1", "h1", |h| {
            h.session_options.clone_from(&options);
        })
        .unwrap();

    f.execute("client", vec![rename("r1", "h1", "renamed")]);
    let h = stored(&f, "r1", "h1");
    assert_eq!(h.name, "renamed");
    assert_eq!(h.session_options, options);

    let mut born = harness("h2");
    born.session_options.clone_from(&options);
    f.execute("client", add("r1", born));
    assert!(stored(&f, "r1", "h2").session_options.is_empty());

    let mut r2 = room_with("r2", &["h3"]);
    r2.harnesses[0].session_options.clone_from(&options);
    f.execute("client", vec![C::CreateRoom { room: r2 }]);
    assert!(stored(&f, "r2", "h3").session_options.is_empty());
}

// The room gate (#842) is the daemon's verdict: no client write moves it.

fn gated_fixture() -> Fixture {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    f.store
        .edit_room("daemon-gate", "r1", |r| {
            r.gate = Some(skein_proto::rooms::RoomGate::RepoMismatch);
        })
        .unwrap();
    f
}

#[test]
fn patch_room_naming_the_gate_is_refused_owned_field() {
    let f = gated_fixture();
    let rev = f.stored_room("r1").revision;
    let out = f.execute(
        "client",
        vec![C::PatchRoom {
            room_id: "r1".into(),
            expected_revision: rev,
            fields: serde_json::json!({"task": "x", "gate": null})
                .as_object()
                .unwrap()
                .clone(),
        }],
    );
    assert_eq!(super::refusals(&out), [(0, "owned_field")]);
    let r = f.stored_room("r1");
    assert_eq!(r.gate, Some(skein_proto::rooms::RoomGate::RepoMismatch));
    assert_eq!(r.task, "", "nothing of the patch was merged");
    assert_eq!(r.revision, rev);
}

#[test]
fn a_client_command_keeps_the_stored_gate_and_a_new_room_starts_ungated() {
    let f = gated_fixture();
    f.execute(
        "client",
        vec![C::RenameRoom {
            room_id: "r1".into(),
            name: "renamed".into(),
        }],
    );
    let r = f.stored_room("r1");
    assert_eq!(r.name, "renamed");
    assert_eq!(r.gate, Some(skein_proto::rooms::RoomGate::RepoMismatch));

    let mut other = room_with("r2", &[]);
    other.gate = Some(skein_proto::rooms::RoomGate::MissingFolder);
    f.execute("client", vec![C::CreateRoom { room: other }]);
    assert_eq!(f.stored_room("r2").gate, None, "a create starts ungated");
}

#[test]
fn archiving_a_room_clears_its_gate() {
    let f = gated_fixture();
    let out = f.execute(
        "client",
        vec![C::ArchiveRoom {
            room_id: "r1".into(),
            closed_by: None,
        }],
    );
    assert!(out.refused.is_empty(), "{:?}", out.refused);
    let r = f.stored_room("r1");
    assert!(r.archived.is_some());
    assert_eq!(r.gate, None);
}

// The repo facts (#842): the daemon's verdict writes `repoRoot` and
// `repoIdentity`; a client reaches them only through create and repoint.

fn identity(root: &str) -> skein_proto::rooms::RepoIdentity {
    skein_proto::rooms::RepoIdentity {
        root_commits: vec![root.repeat(40)],
        origin_url: None,
    }
}

fn repo_fixture() -> Fixture {
    let mut r = room_with("r1", &["h1"]);
    r.repo_root = Some("/stored/root".into());
    r.repo_identity = Some(identity("a"));
    Fixture::with_rooms(&[r])
}

#[test]
fn patch_room_naming_repo_root_or_repo_identity_is_refused_owned_field() {
    for field in ["repoRoot", "repoIdentity"] {
        let f = repo_fixture();
        let rev = f.stored_room("r1").revision;
        let mut fields = serde_json::Map::new();
        fields.insert("task".into(), serde_json::json!("x"));
        fields.insert(field.into(), serde_json::Value::Null);
        let out = f.execute(
            "client",
            vec![C::PatchRoom {
                room_id: "r1".into(),
                expected_revision: rev,
                fields,
            }],
        );
        assert_eq!(super::refusals(&out), [(0, "owned_field")], "{field}");
        let r = f.stored_room("r1");
        assert_eq!(r.repo_root.as_deref(), Some("/stored/root"), "{field}");
        assert_eq!(r.repo_identity, Some(identity("a")), "{field}");
        assert_eq!(r.task, "", "nothing of the patch was merged");
        assert_eq!(r.revision, rev);
    }
}

#[test]
fn create_room_keeps_the_repo_root_and_identity_its_record_carries() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let mut r2 = room_with("r2", &["h2"]);
    r2.repo_root = Some("/new/root".into());
    r2.repo_identity = Some(identity("c"));
    f.execute("client", vec![C::CreateRoom { room: r2 }]);
    let r = f.stored_room("r2");
    assert_eq!(r.repo_root.as_deref(), Some("/new/root"));
    assert_eq!(r.repo_identity, Some(identity("c")));
}

#[test]
fn repoint_room_parameters_land() {
    let f = repo_fixture();
    let out = f.execute(
        "client",
        vec![C::RepointRoom {
            room_id: "r1".into(),
            cwd: "/new/cwd".into(),
            repo_root: Some("/new/root".into()),
            repo_identity: Some(identity("d")),
        }],
    );
    assert!(out.refused.is_empty(), "{:?}", out.refused);
    let r = f.stored_room("r1");
    assert_eq!(r.cwd.as_deref(), Some("/new/cwd"));
    assert_eq!(r.repo_root.as_deref(), Some("/new/root"));
    assert_eq!(r.repo_identity, Some(identity("d")));
}
