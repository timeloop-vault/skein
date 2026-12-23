//! The marker, and [`UsageRebuild::run`]'s refusals.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use super::super::{UsageRebuild, VERSION};
use super::*;
use crate::event_sink::EventSink;
use crate::room_store::RoomStore;

struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

fn done(fx: &Fx) -> bool {
    fx.db.usage_rebuild_done(VERSION).unwrap()
}

/// A transcript with one response its harness has not recorded.
fn fixture() -> (Fx, Vec<Room>) {
    let fx = Fx::new();
    let rows = [reply("1", 10), closer(11)];
    fx.session("s1", &rows);
    fx.history("h1", "r1", &rows);
    (fx, vec![room("r1", &[claude("h1", "s1")])])
}

fn rebuilder(fx: &Fx) -> (Arc<RoomStore>, UsageRebuild) {
    let store = RoomStore::new(Arc::clone(&fx.db), Arc::new(NoEvents));
    let rebuild = UsageRebuild::new(Arc::clone(&fx.db), Arc::clone(&store));
    (store, rebuild)
}

#[test]
fn the_marker_is_set_only_by_a_pass_that_had_a_claude_harness() {
    let (fx, rooms) = fixture();
    let (store, rebuild) = rebuilder(&fx);
    store
        .fill(vec![room("r2", &[harness("oc", "opencode", None)])])
        .unwrap();
    assert_eq!(
        rebuild.run(fx.home.path()).unwrap(),
        UsageRebuildReport::default()
    );
    assert!(!done(&fx));
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    rebuild.run(fx.home.path()).unwrap();
    assert!(done(&fx));
}

/// The fixture with its transcript written a minute ago, on the real clock
/// [`UsageRebuild::run`] reads.
fn young_fixture() -> (Fx, Vec<Room>, PathBuf) {
    let fx = Fx::new();
    let rows = [reply("1", 10)];
    let path = fx.session("s1", &rows);
    set_age(&path, crate::review::now_ms(), 60_000);
    fx.history("h1", "r1", &rows);
    (fx, vec![room("r1", &[claude("h1", "s1")])], path)
}

#[test]
fn a_run_that_deferred_a_response_sets_no_marker() {
    let (fx, rooms, _) = young_fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    assert_eq!(rebuild.run(fx.home.path()).unwrap().deferred, 1);
    assert!(!done(&fx));
}

#[test]
fn the_second_pass_writes_what_the_first_deferred() {
    let (fx, rooms, path) = young_fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    let waited = Cell::new(None);
    rebuild
        .run_and_settle(fx.home.path(), |d| {
            assert!(!done(&fx));
            waited.set(Some(d));
            set_age(&path, crate::review::now_ms(), HOUR_MS);
        })
        .unwrap();
    assert_eq!(waited.get(), Some(Duration::from_mins(11)));
    assert_eq!(fx.sources("h1"), ["msg_1"]);
    assert!(done(&fx));
}

#[test]
fn the_second_pass_sets_the_marker_even_if_it_defers_again() {
    let (fx, rooms, _) = young_fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    rebuild.run_and_settle(fx.home.path(), |_| {}).unwrap();
    assert!(fx.usage("h1").is_empty());
    assert!(done(&fx));
}

#[test]
fn a_failed_second_pass_sets_no_marker() {
    let (fx, rooms, _) = young_fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    let raw = rusqlite::Connection::open(fx.db_path()).unwrap();
    let break_db = |_| {
        raw.execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON usage_rebuild_harness \
             BEGIN SELECT RAISE(ABORT, 'boom'); END",
        )
        .unwrap();
    };
    rebuild
        .run_and_settle(fx.home.path(), break_db)
        .unwrap_err();
    assert!(!done(&fx));
}

#[test]
fn a_database_error_leaves_the_marker_unset_and_the_guard_free() {
    let (fx, rooms) = fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    let raw = rusqlite::Connection::open(fx.db_path()).unwrap();
    raw.execute_batch(
        "CREATE TRIGGER boom BEFORE INSERT ON usage_rebuild_harness \
         BEGIN SELECT RAISE(ABORT, 'boom'); END",
    )
    .unwrap();
    let err = rebuild.run(fx.home.path()).unwrap_err();
    assert!(err.contains("boom"), "{err}");
    assert!(!done(&fx));

    raw.execute_batch("DROP TRIGGER boom").unwrap();
    rebuild.run(fx.home.path()).unwrap();
    assert!(done(&fx));
}

#[test]
fn run_needs_loaded_rooms() {
    let (fx, rooms) = fixture();
    let (store, rebuild) = rebuilder(&fx);
    let err = rebuild.run(fx.home.path()).unwrap_err();
    assert!(err.contains("not loaded"), "{err}");
    assert!(!done(&fx));
    store.fill(rooms).unwrap();
    assert_eq!(rebuild.run(fx.home.path()).unwrap().rows_written, 1);
}

#[test]
fn a_second_run_is_refused_while_one_is_going() {
    let (fx, rooms) = fixture();
    let (store, rebuild) = rebuilder(&fx);
    store.fill(rooms).unwrap();
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (loader, db) = (&store, &fx.db);
    std::thread::scope(|scope| {
        // A reload holds the store lock, which parks the first run.
        scope.spawn(move || {
            loader.load_with(|| {
                held_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                db.load_all()
            })
        });
        held_rx.recv().unwrap();
        let first = scope.spawn(|| rebuild.run(fx.home.path()));
        while !rebuild.running.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        let err = rebuild.run(fx.home.path()).unwrap_err();
        release_tx.send(()).unwrap();
        assert!(err.contains("already running"), "{err}");
        first.join().unwrap().unwrap();
    });
    assert!(!rebuild.running.load(Ordering::SeqCst));
}
