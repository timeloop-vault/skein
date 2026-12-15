//! The load wiring: when the runner's worker is poked.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use skein_proto::rooms::Room;

use super::RoomsLoader;
use crate::db::test_support::fresh_db;
use crate::event_sink::EventSink;
use crate::room_store::RoomStore;

struct Quiet;

impl EventSink for Quiet {
    fn emit_json(&self, _: &str, _: String) -> Result<(), String> {
        Ok(())
    }
}

fn setup() -> (tempfile::TempDir, Arc<crate::db::Database>, Arc<RoomStore>) {
    let (dir, db) = fresh_db();
    let db = Arc::new(db);
    let store = RoomStore::new(Arc::clone(&db), Arc::new(Quiet));
    (dir, db, store)
}

/// A loader whose `ready` counts its calls.
fn counting() -> (RoomsLoader, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let loader = RoomsLoader::new(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    (loader, calls)
}

fn a_room() -> Room {
    serde_json::from_value(serde_json::json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": ""
    }))
    .unwrap()
}

#[test]
fn a_load_arms_the_worker_every_time() {
    let (_dir, db, store) = setup();
    db.write_room_rows(&[a_room()], &[], None).unwrap();
    let (loader, calls) = counting();

    assert_eq!(loader.load_rooms(&db, &store).unwrap().rooms.len(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    loader.start_rooms(&db, &store).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2, "later loads poke again");
}

#[test]
fn a_load_with_no_rooms_still_arms_the_worker() {
    // #956: a daemon that boots with no rooms must still start what the
    // worker alone starts, so an empty load pokes `ready`.
    let (_dir, db, store) = setup();
    let (loader, calls) = counting();

    let empty = loader.load_rooms(&db, &store).unwrap();
    assert!(empty.rooms.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 1, "an empty load arms");
}

#[test]
fn a_failed_load_does_not_arm_the_worker() {
    let (_dir, db, store) = setup();
    db.write_room_rows(&[a_room()], &[], None).unwrap();
    // Spend the database's first load: it would otherwise start the room
    // backup on a thread with its own connection, which races the table drop
    // and repair below ("database is locked").
    db.load_all().unwrap();
    let (loader, calls) = counting();

    crate::db::test_support::break_room_writes(&db);
    assert!(loader.load_rooms(&db, &store).is_err());
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "a failed load starts nothing"
    );

    crate::db::test_support::repair_room_writes(&db);
    loader.load_rooms(&db, &store).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
