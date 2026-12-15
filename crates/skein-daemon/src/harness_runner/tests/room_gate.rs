//! The daemon-side room gate (#842), end to end with no client attached:
//! the rooms load looks at every folder, the reconcile worker starts only
//! the ungated rooms' harnesses, and a view's refused ensure writes the
//! verdict too.

use skein_proto::room_mutations::ROOMS_CHANGED_EVENT;
use skein_proto::rooms::{RepoIdentity, RoomGate};

use super::*;
use crate::git::repo_identity_impl;
use crate::harness_runner::Refusal;

/// A repo at `dir` with one root commit; `message` keeps the root id distinct.
fn init_repo(dir: &Path, message: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let repo = git2::Repository::init(dir).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let tree_id = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])
        .unwrap();
}

fn identity_of(dir: &Path) -> RepoIdentity {
    let dto = repo_identity_impl(&dir.to_string_lossy()).unwrap().unwrap();
    RepoIdentity {
        root_commits: dto.root_commits,
        origin_url: None,
    }
}

fn claude(id: &str) -> Harness {
    harness(id, "claude", Some(vec!["claude".to_owned()]), None)
}

fn running(fx: &Fx, id: &str) -> bool {
    fx.runner().pty_id(id).is_some()
}

fn stored(fx: &Fx, id: &str) -> Room {
    fx.daemon
        .rooms
        .rooms()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
}

/// The `rooms-changed` events the gate caused so far.
fn gate_events(fx: &Fx) -> usize {
    fx.events
        .0
        .lock()
        .iter()
        .filter(|(name, payload)| {
            name == ROOMS_CHANGED_EVENT
                && serde_json::from_str::<Value>(payload)
                    .is_ok_and(|v| v["origin"] == crate::room_gate::GATE_ORIGIN)
        })
        .count()
}

#[test]
fn a_cold_daemon_starts_only_the_ungated_rooms_and_stores_every_verdict() {
    let fx = Fx::new();
    let base = fx.dir.path().join("rooms");

    // r-missing: the folder is gone. r-other: a different repo than recorded.
    // r-fill: a repo with nothing recorded. r-plain: a plain folder, nothing
    // recorded. r-shallow: a shallow clone, nothing recorded.
    let other = base.join("other");
    init_repo(&other, "the repo now at the path");
    let fill = base.join("fill");
    init_repo(&fill, "fill me");
    let plain = base.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let shallow = base.join("shallow");
    init_repo(&shallow, "shallow one");
    let head = git2::Repository::open(&shallow)
        .unwrap()
        .head()
        .unwrap()
        .target()
        .unwrap();
    std::fs::write(shallow.join(".git").join("shallow"), format!("{head}\n")).unwrap();

    let mut mismatched = room("r-other", &other, vec![claude("h-other")]);
    mismatched.repo_identity = Some(RepoIdentity {
        root_commits: vec!["0".repeat(40)],
        origin_url: None,
    });
    for r in [
        room(
            "r-missing",
            &base.join("missing"),
            vec![claude("h-missing")],
        ),
        mismatched,
        room("r-fill", &fill, vec![claude("h-fill")]),
        room("r-plain", &plain, vec![claude("h-plain")]),
        room("r-shallow", &shallow, vec![claude("h-shallow")]),
    ] {
        fx.create(r);
    }

    // A cold start over the stored rows; the worker is paused, so the load
    // judges nothing (it does no gate work) and the one pass below is the
    // worker's: open rooms judged, then the starts, then the archived ones.
    let fx = fx.restarted();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.daemon.start_rooms().unwrap();
    assert_eq!(
        stored(&fx, "r-missing").gate,
        None,
        "the load judges nothing"
    );
    let mut seen = std::collections::HashMap::new();
    fx.runner().worker_pass_now(&mut seen);

    assert_eq!(stored(&fx, "r-missing").gate, Some(RoomGate::MissingFolder));
    assert_eq!(stored(&fx, "r-other").gate, Some(RoomGate::RepoMismatch));
    for ungated in ["r-fill", "r-plain", "r-shallow"] {
        assert_eq!(stored(&fx, ungated).gate, None, "{ungated}");
    }
    assert_eq!(
        stored(&fx, "r-fill").repo_identity,
        Some(identity_of(&fill)),
        "backfilled"
    );
    assert_eq!(stored(&fx, "r-plain").repo_identity, None);
    assert_eq!(stored(&fx, "r-shallow").repo_identity, None);
    assert_eq!(
        stored(&fx, "r-other").repo_identity.unwrap().root_commits,
        vec!["0".repeat(40)],
        "a mismatched room keeps what it recorded"
    );
    assert_eq!(gate_events(&fx), 1, "one batch for the whole pass");

    // The gated rooms' harnesses were never spawned.
    for id in ["h-fill", "h-plain", "h-shallow"] {
        assert!(running(&fx, id), "{id} starts");
    }
    for id in ["h-missing", "h-other"] {
        assert!(!running(&fx, id), "{id} stays down");
    }
    assert_eq!(fx.runner().spawned_argv().len(), 3);
    // The worker's own refusals found the verdict already there.
    assert_eq!(gate_events(&fx), 1);

    // A second load with nothing changed adds nothing.
    fx.daemon
        .rooms_loader
        .load_rooms(&fx.daemon.db, &fx.daemon.rooms)
        .unwrap();
    fx.runner().worker_pass_now(&mut seen);
    assert_eq!(
        gate_events(&fx),
        1,
        "no further rooms-changed from the gate"
    );
    assert_eq!(fx.runner().spawned_argv().len(), 3);
    assert!(!running(&fx, "h-missing") && !running(&fx, "h-other"));
}

#[test]
fn a_view_ensure_refused_for_a_folder_deleted_after_the_load_sets_the_gate() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.create(room("r1", &fx.work, vec![claude("h1")]));
    fx.daemon.start_rooms().unwrap();
    assert_eq!(stored(&fx, "r1").gate, None);

    std::fs::remove_dir_all(&fx.work).unwrap();
    let before = stored(&fx, "r1").revision;
    let err = fx.ensure(false, None).err().expect("refused");
    assert!(
        matches!(err, EnsureError::Refused(Refusal::FolderMissing)),
        "{err}"
    );
    let r = stored(&fx, "r1");
    assert_eq!(r.gate, Some(RoomGate::MissingFolder));
    assert_eq!(r.revision, before + 1);
    assert!(!running(&fx, "h1"));
}

#[test]
fn a_view_ensure_refused_for_a_repo_swapped_after_the_load_sets_the_gate() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    init_repo(&fx.work, "the original");
    let mut r = room("r1", &fx.work, vec![claude("h1")]);
    r.repo_identity = Some(identity_of(&fx.work));
    fx.create(r);
    fx.daemon.start_rooms().unwrap();
    assert_eq!(stored(&fx, "r1").gate, None, "the same repo at load");

    std::fs::remove_dir_all(&fx.work).unwrap();
    init_repo(&fx.work, "a different history");
    let err = fx.ensure(false, None).err().expect("refused");
    assert!(
        matches!(err, EnsureError::Refused(Refusal::RepoMismatch)),
        "{err}"
    );
    assert_eq!(stored(&fx, "r1").gate, Some(RoomGate::RepoMismatch));
    assert!(!running(&fx, "h1"));
}

#[test]
fn a_gate_that_lifts_starts_the_harness_with_no_view_and_only_once() {
    let fx = Fx::new();
    let missing = fx.dir.path().join("rooms").join("comes-back");
    fx.create(room("r1", &missing, vec![claude("h1")]));

    let fx = fx.restarted();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.daemon.start_rooms().unwrap();
    fx.runner()
        .worker_pass_now(&mut std::collections::HashMap::new());
    assert_eq!(stored(&fx, "r1").gate, Some(RoomGate::MissingFolder));
    assert!(!running(&fx, "h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 0);

    // The folder comes back and the gate is rechecked; no view asks for it.
    std::fs::create_dir_all(&missing).unwrap();
    let gate = crate::room_gate::recheck_gate(&fx.daemon.rooms, "r1").unwrap();
    assert_eq!(gate, None);
    fx.runner().reconcile_now();
    assert!(running(&fx, "h1"), "the reconcile starts it");
    assert_eq!(fx.runner().spawned_argv().len(), 1);

    fx.runner().reconcile_now();
    assert_eq!(fx.runner().spawned_argv().len(), 1, "not spawned again");
}

// The worker's re-evaluation (#842): a create, a repoint or an unarchive is
// judged by the worker before its start pass, with no client attached.

fn exec(fx: &Fx, cmd: skein_proto::room_commands::RoomCommand) {
    let out = fx.daemon.rooms.execute("test", vec![cmd]).unwrap();
    assert!(out.refused.is_empty(), "{:?}", out.refused);
}

/// A fixture whose worker runs, over stand-in shells.
fn live() -> Fx {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner().pause_worker(false);
    fx
}

fn gate_of(fx: &Fx, id: &str) -> Option<RoomGate> {
    stored(fx, id).gate
}

fn repoint(fx: &Fx, cwd: &Path) {
    exec(
        fx,
        skein_proto::room_commands::RoomCommand::RepointRoom {
            room_id: "r1".to_owned(),
            cwd: cwd.to_string_lossy().into_owned(),
            repo_root: None,
            repo_identity: None,
        },
    );
}

fn add_harness(fx: &Fx, id: &str) {
    exec(
        fx,
        skein_proto::room_commands::RoomCommand::AddHarness {
            room_id: "r1".to_owned(),
            harness: claude(id),
            activate: false,
        },
    );
}

#[test]
fn the_worker_gates_a_room_created_with_a_missing_folder_and_starts_nothing() {
    let fx = live();
    let missing = fx.dir.path().join("rooms").join("never-made");
    fx.create(room("r1", &missing, vec![claude("h1")]));

    assert!(wait_until(
        || gate_of(&fx, "r1") == Some(RoomGate::MissingFolder)
    ));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!running(&fx, "h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 0);
}

#[test]
fn the_worker_gates_a_repoint_to_another_repo_and_clears_it_on_the_way_back() {
    let fx = live();
    let base = fx.dir.path().join("rooms");
    let (a, b) = (base.join("a"), base.join("b"));
    init_repo(&a, "repo a");
    init_repo(&b, "repo b");
    let mut r = room("r1", &a, vec![claude("h1")]);
    r.repo_identity = Some(identity_of(&a));
    fx.create(r);
    assert!(wait_until(|| running(&fx, "h1")), "the right repo starts");
    assert_eq!(gate_of(&fx, "r1"), None);

    // The repoint is judged by the worker; the new harness is not started.
    repoint(&fx, &b);
    assert!(wait_until(
        || gate_of(&fx, "r1") == Some(RoomGate::RepoMismatch)
    ));
    assert_eq!(
        stored(&fx, "r1").repo_identity,
        Some(identity_of(&a)),
        "the recorded identity is kept"
    );
    add_harness(&fx, "h2");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!running(&fx, "h2"), "a gated room starts nothing");

    // Back to the right repo: the gate clears and the harness starts.
    repoint(&fx, &a);
    assert!(wait_until(|| gate_of(&fx, "r1").is_none()));
    assert!(
        wait_until(|| running(&fx, "h2")),
        "the lifted gate starts it"
    );
}

#[test]
fn the_worker_gates_a_room_unarchived_into_another_repo() {
    let fx = live();
    let base = fx.dir.path().join("rooms");
    let now_here = base.join("now-here");
    init_repo(&now_here, "the repo now at the path");
    let mut r = room("r1", &now_here, vec![claude("h1")]);
    r.repo_identity = Some(RepoIdentity {
        root_commits: vec!["0".repeat(40)],
        origin_url: None,
    });
    r.archived = Some(5);
    fx.create(r);

    exec(
        &fx,
        skein_proto::room_commands::RoomCommand::UnarchiveRoom {
            room_id: "r1".to_owned(),
        },
    );
    assert!(wait_until(
        || gate_of(&fx, "r1") == Some(RoomGate::RepoMismatch)
    ));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!running(&fx, "h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 0);
}

#[test]
fn a_pass_with_no_cwd_or_archived_change_looks_at_no_folder() {
    let fx = live();
    let missing = fx.dir.path().join("rooms").join("comes-back");
    fx.create(room("r1", &missing, vec![claude("h1")]));
    assert!(wait_until(
        || gate_of(&fx, "r1") == Some(RoomGate::MissingFolder)
    ));

    // The folder is back, but nothing the worker keys on changed: a plain
    // poke does not look again (only a load's `request_reconcile` does), so
    // the gate stays and nothing starts.
    std::fs::create_dir_all(&missing).unwrap();
    let events = gate_events(&fx);
    fx.runner().reconcile(&[]);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(gate_of(&fx, "r1"), Some(RoomGate::MissingFolder));
    assert!(!running(&fx, "h1"));
    assert_eq!(gate_events(&fx), events);

    // An explicit look lifts it, and the worker starts the harness.
    assert_eq!(
        crate::room_gate::recheck_gate(&fx.daemon.rooms, "r1").unwrap(),
        None
    );
    assert!(wait_until(|| running(&fx, "h1")));
}

#[test]
fn one_pass_gates_the_open_room_before_the_starts_and_backfills_the_archived_one() {
    let fx = Fx::new();
    let base = fx.dir.path().join("rooms");
    let missing = base.join("missing");
    let old = base.join("old");
    init_repo(&old, "an archived repo");
    fx.create(room("r-open", &missing, vec![claude("h-open")]));
    let mut archived = room("r-old", &old, vec![claude("h-old")]);
    archived.archived = Some(5);
    fx.create(archived);

    let fx = fx.restarted();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.daemon.start_rooms().unwrap();
    let mut seen = std::collections::HashMap::new();
    fx.runner().worker_pass_now(&mut seen);

    assert_eq!(stored(&fx, "r-open").gate, Some(RoomGate::MissingFolder));
    assert_eq!(fx.runner().spawned_argv().len(), 0, "never spawned");
    assert!(!fx.runner().applied.lock().contains_key("h-open"));
    let old_room = stored(&fx, "r-old");
    assert_eq!(old_room.gate, None);
    assert_eq!(
        old_room.repo_identity,
        Some(identity_of(&old)),
        "backfilled"
    );
    assert!(!running(&fx, "h-old"), "an archived room starts nothing");
    let events = gate_events(&fx);
    assert_eq!(
        events, 2,
        "one batch for the open rooms, one for the archived"
    );

    // A second load with nothing changed looks again (the flag) and writes
    // nothing.
    fx.daemon
        .rooms_loader
        .load_rooms(&fx.daemon.db, &fx.daemon.rooms)
        .unwrap();
    fx.runner().worker_pass_now(&mut seen);
    assert_eq!(gate_events(&fx), events);

    // The flag is what makes the look: with the folder back, a pass with no
    // load keeps the gate, and the next load lifts it.
    std::fs::create_dir_all(&missing).unwrap();
    fx.runner().worker_pass_now(&mut seen);
    assert_eq!(stored(&fx, "r-open").gate, Some(RoomGate::MissingFolder));
    fx.daemon
        .rooms_loader
        .load_rooms(&fx.daemon.db, &fx.daemon.rooms)
        .unwrap();
    fx.runner().worker_pass_now(&mut seen);
    assert_eq!(stored(&fx, "r-open").gate, None);
    assert!(running(&fx, "h-open"));
}

#[test]
fn a_harness_whose_own_folder_is_missing_is_refused_without_gating_the_room() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    let own = fx.dir.path().join("harness-folder");
    let mut h = claude("h1");
    h.cwd = Some(own.to_string_lossy().into_owned());
    fx.create(room("r1", &fx.work, vec![h]));

    fx.runner().reconcile_now();
    assert!(!running(&fx, "h1"));
    assert_eq!(stored(&fx, "r1").gate, None, "the room's folder is fine");
    assert!(
        !fx.runner().applied.lock().contains_key("h1"),
        "a refused start is not an applied one"
    );

    std::fs::create_dir_all(&own).unwrap();
    fx.runner().reconcile_now();
    assert!(running(&fx, "h1"), "the next pass tries again");
    assert_eq!(stored(&fx, "r1").gate, None);
}

#[test]
fn a_size_note_alone_runs_no_room_look_and_no_start_pass() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    // Never judged: the worker is paused while the room is created.
    let missing = fx.dir.path().join("rooms").join("never-looked-at");
    fx.create(room("r1", &missing, vec![claude("h1")]));
    let size = skein_proto::rooms::TermSize {
        rows: 31,
        cols: 101,
    };
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| h.last_size = Some(size))
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    fx.runner().pause_worker(false);

    // The same size as stored: the flush writes nothing, so nothing pokes
    // the worker besides the size note itself.
    fx.runner().note_harness_size("h1", "r1", (31, 101));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(stored(&fx, "r1").gate, None, "no look at the folder");
    assert_eq!(fx.runner().spawned_argv().len(), 0);

    // A real poke runs the pass.
    fx.runner().reconcile(&[]);
    assert!(wait_until(
        || stored(&fx, "r1").gate == Some(RoomGate::MissingFolder)
    ));
}
