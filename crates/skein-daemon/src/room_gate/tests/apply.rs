//! Storing a verdict: the field-level write, its bookkeeping, and the drops.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use skein_proto::room_mutations::{ROOMS_CHANGED_EVENT, RoomsChanged};
use skein_proto::rooms::{Room, RoomGate};
use tempfile::TempDir;

use super::{identity_of, repo, room_at};
use crate::db::test_support::fresh_db;
use crate::event_sink::EventSink;
use crate::room_gate::{
    GATE_ORIGIN, RoomVerdict, apply_verdict, apply_verdicts, confirm_same_repo, evaluate_room,
    note_refusal,
};
use crate::room_store::RoomStore;

const NEVER: Duration = Duration::from_secs(600);

/// What the runner worker's pass does: look at every room, store the verdicts.
fn evaluate_and_store(store: &RoomStore, rooms: &[Room]) {
    let verdicts: Vec<RoomVerdict> = rooms.iter().map(evaluate_room).collect();
    apply_verdicts(store, &verdicts).unwrap();
}

#[derive(Default)]
struct Sink(Mutex<Vec<RoomsChanged>>);

impl EventSink for Sink {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        assert_eq!(event, ROOMS_CHANGED_EVENT);
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&payload).unwrap());
        Ok(())
    }
}

pub(super) struct Fx {
    _dir: TempDir,
    sink: Arc<Sink>,
    pub(super) store: Arc<RoomStore>,
}

impl Fx {
    pub(super) fn with_rooms(rooms: &[Room]) -> Self {
        let (dir, db) = fresh_db();
        let db = Arc::new(db);
        let sink = Arc::new(Sink::default());
        let store = RoomStore::with_delays(Arc::clone(&db), sink.clone(), NEVER, NEVER);
        db.write_room_rows(rooms, &[], None).unwrap();
        store.fill(db.load_all().unwrap().rooms).unwrap();
        Self {
            _dir: dir,
            sink,
            store,
        }
    }

    pub(super) fn room(&self, id: &str) -> Room {
        self.store.rooms().into_iter().find(|r| r.id == id).unwrap()
    }

    pub(super) fn events(&self) -> Vec<RoomsChanged> {
        std::mem::take(&mut *self.sink.0.lock().unwrap())
    }
}

#[test]
fn a_verdict_writes_the_gate_and_the_backfill_and_bumps_the_revision_once() {
    let dir = repo("apply");
    let fx = Fx::with_rooms(&[room_at("r1", dir.path())]);
    let before = fx.room("r1");

    let verdict = evaluate_room(&before);
    assert!(verdict.repo_identity.is_some() && verdict.repo_root.is_some());
    assert!(apply_verdict(&fx.store, &verdict).unwrap());

    let after = fx.room("r1");
    assert_eq!(after.repo_identity, Some(identity_of(dir.path())));
    assert_eq!(after.repo_root, verdict.repo_root);
    assert_eq!(after.gate, None);
    assert_eq!(after.revision, before.revision + 1);
    let events = fx.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].origin, GATE_ORIGIN);

    // Gate set, then cleared again by a later verdict.
    let gone = TempDir::new().unwrap();
    let mut missing = after.clone();
    missing.cwd = Some(gone.path().join("nope").to_string_lossy().into_owned());
    let fx2 = Fx::with_rooms(&[missing.clone()]);
    assert!(apply_verdict(&fx2.store, &evaluate_room(&missing)).unwrap());
    assert_eq!(fx2.room("r1").gate, Some(RoomGate::MissingFolder));
    assert_eq!(fx2.room("r1").revision, missing.revision + 1);
}

fn keeping(room: &Room) -> RoomVerdict {
    RoomVerdict {
        room_id: room.id.clone(),
        cwd: room.cwd.clone(),
        archived: false,
        stored_identity: room.repo_identity.clone(),
        gate: None,
        repo_root: None,
        repo_identity: None,
        keep_gate: true,
    }
}

#[test]
fn a_keep_gate_verdict_leaves_a_stored_gate_and_an_empty_one_as_they_are() {
    let dir = repo("keep");
    let mut gated = room_at("gated", dir.path());
    gated.gate = Some(RoomGate::RepoMismatch);
    let open = room_at("open", dir.path());
    let fx = Fx::with_rooms(&[gated.clone(), open.clone()]);

    assert!(!apply_verdict(&fx.store, &keeping(&gated)).unwrap());
    assert!(!apply_verdict(&fx.store, &keeping(&open)).unwrap());
    assert_eq!(fx.room("gated").gate, Some(RoomGate::RepoMismatch));
    assert_eq!(fx.room("open").gate, None);
    assert!(fx.events().is_empty(), "nothing changed, nothing sent");

    // keep_gate only protects the gate: a backfill the verdict carries is
    // still applied (evaluate_room never sets both).
    let mut with_backfill = keeping(&gated);
    with_backfill.repo_identity = Some(identity_of(dir.path()));
    assert!(apply_verdict(&fx.store, &with_backfill).unwrap());
    let after = fx.room("gated");
    assert_eq!(after.gate, Some(RoomGate::RepoMismatch));
    assert_eq!(after.repo_identity, Some(identity_of(dir.path())));
}

#[test]
fn an_unchanged_verdict_writes_nothing_and_broadcasts_nothing() {
    let dir = repo("unchanged");
    let fx = Fx::with_rooms(&[room_at("r1", dir.path())]);
    let verdict = evaluate_room(&fx.room("r1"));
    assert!(apply_verdict(&fx.store, &verdict).unwrap());
    fx.events();
    let settled = fx.room("r1");

    let again = evaluate_room(&settled);
    assert_eq!(again.repo_root, None);
    assert_eq!(again.repo_identity, None);
    assert!(!apply_verdict(&fx.store, &again).unwrap());
    // The same stale verdict a second time changes nothing either.
    assert!(!apply_verdict(&fx.store, &verdict).unwrap());
    assert_eq!(apply_verdicts(&fx.store, &[again]).unwrap(), 0);
    assert_eq!(fx.room("r1").revision, settled.revision);
    assert!(fx.events().is_empty());
}

#[test]
fn a_verdict_for_another_cwd_or_archived_state_is_dropped() {
    let dir = repo("dropped");
    let other = TempDir::new().unwrap();
    let fx = Fx::with_rooms(&[room_at("r1", dir.path())]);
    let before = fx.room("r1");
    let verdict = evaluate_room(&before);
    assert!(verdict.repo_identity.is_some());

    // Repointed after the look.
    let repointed = RoomVerdict {
        cwd: Some(other.path().to_string_lossy().into_owned()),
        ..verdict.clone()
    };
    assert!(!apply_verdict(&fx.store, &repointed).unwrap());
    // Archived state differs from the one it looked at.
    let archived = RoomVerdict {
        archived: true,
        ..verdict.clone()
    };
    assert!(!apply_verdict(&fx.store, &archived).unwrap());
    // Another room entirely.
    let stranger = RoomVerdict {
        room_id: "nope".into(),
        ..verdict
    };
    assert!(!apply_verdict(&fx.store, &stranger).unwrap());

    let after = fx.room("r1");
    assert_eq!(after.repo_identity, None);
    assert_eq!(after.revision, before.revision);
    assert!(fx.events().is_empty());
}

#[test]
fn the_load_pass_batches_one_event_and_one_bump_per_changed_room() {
    let a = repo("batch a");
    let gone = TempDir::new().unwrap();
    let plain = TempDir::new().unwrap();
    let rooms = [
        room_at("r1", a.path()),
        room_at("r2", &gone.path().join("nope")),
        room_at("r3", plain.path()),
    ];
    let fx = Fx::with_rooms(&rooms);

    evaluate_and_store(&fx.store, &fx.store.rooms());
    let events = fx.events();
    assert_eq!(events.len(), 1, "one batch, one event");
    assert_eq!(events[0].origin, GATE_ORIGIN);
    assert_eq!(fx.room("r1").revision, rooms[0].revision + 1);
    assert_eq!(fx.room("r2").revision, rooms[1].revision + 1);
    assert_eq!(
        fx.room("r3").revision,
        rooms[2].revision,
        "nothing to write"
    );
    assert_eq!(fx.room("r2").gate, Some(RoomGate::MissingFolder));

    // Running it again with nothing changed emits nothing.
    evaluate_and_store(&fx.store, &fx.store.rooms());
    assert!(fx.events().is_empty());
}

#[test]
fn a_gate_clears_when_the_folder_is_back() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("later");
    let fx = Fx::with_rooms(&[room_at("r1", &path)]);
    evaluate_and_store(&fx.store, &fx.store.rooms());
    assert_eq!(fx.room("r1").gate, Some(RoomGate::MissingFolder));

    std::fs::create_dir(&path).unwrap();
    evaluate_and_store(&fx.store, &fx.store.rooms());
    assert_eq!(fx.room("r1").gate, None);
}

#[test]
fn note_refusal_sets_the_gate_and_skips_an_archived_room() {
    let dir = TempDir::new().unwrap();
    let mut archived = room_at("r2", dir.path());
    archived.archived = Some(9);
    let fx = Fx::with_rooms(&[room_at("r1", dir.path()), archived]);

    note_refusal(&fx.store, "r1", RoomGate::RepoMismatch, None);
    assert_eq!(fx.room("r1").gate, Some(RoomGate::RepoMismatch));
    assert_eq!(fx.room("r1").revision, 1);
    let events = fx.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].origin, GATE_ORIGIN);

    // The same refusal again is not a change.
    note_refusal(&fx.store, "r1", RoomGate::RepoMismatch, None);
    assert!(fx.events().is_empty());

    note_refusal(&fx.store, "r2", RoomGate::MissingFolder, None);
    assert_eq!(fx.room("r2").gate, None);
    assert_eq!(fx.room("r2").revision, 0);
    assert!(fx.events().is_empty());

    // A room that is not stored is a quiet no-op.
    note_refusal(&fx.store, "ghost", RoomGate::MissingFolder, None);
    assert!(fx.events().is_empty());
}

#[test]
fn a_verdict_made_against_an_older_identity_is_dropped_after_a_confirm() {
    let a = repo("stale a");
    let b = repo("stale b");
    let mut room = room_at("r1", b.path());
    room.repo_identity = Some(identity_of(a.path()));
    let fx = Fx::with_rooms(&[room]);

    // The worker's look: a mismatch against the old identity.
    let verdict = evaluate_room(&fx.room("r1"));
    assert_eq!(verdict.gate, Some(RoomGate::RepoMismatch));

    // Meanwhile the user confirms it is the same repo.
    confirm_same_repo(&fx.store, "r1").unwrap();
    assert_eq!(fx.room("r1").gate, None);
    fx.events();

    assert!(!apply_verdict(&fx.store, &verdict).unwrap());
    assert_eq!(fx.room("r1").gate, None);
    // The same for a refusal judged against the old identity.
    note_refusal(
        &fx.store,
        "r1",
        RoomGate::RepoMismatch,
        Some(&identity_of(a.path())),
    );
    assert_eq!(fx.room("r1").gate, None);
    assert!(fx.events().is_empty());
}

#[test]
fn a_refusal_for_a_room_with_no_cwd_sets_no_gate() {
    let dir = TempDir::new().unwrap();
    let mut room = room_at("r1", dir.path());
    room.cwd = None;
    room.harnesses.clear();
    let fx = Fx::with_rooms(&[room]);
    assert_eq!(
        evaluate_room(&fx.room("r1")).gate,
        None,
        "the gate never gates it"
    );
    note_refusal(&fx.store, "r1", RoomGate::MissingFolder, None);
    assert_eq!(fx.room("r1").gate, None);
    assert!(fx.events().is_empty());
}
