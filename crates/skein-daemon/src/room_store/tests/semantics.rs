//! What a batch of commands does to the room list, which refusals it reports
//! and which events it emits.

use serde_json::json;
use skein_proto::room_commands::RoomCommand as C;
use skein_proto::rooms::Room;

use super::{Fixture, harness, ids, refusals, room, room_with, summarize};

fn rename(id: &str, name: &str) -> C {
    C::RenameRoom {
        room_id: id.into(),
        name: name.into(),
    }
}

fn add_harness(room_id: &str, id: &str) -> C {
    C::AddHarness {
        room_id: room_id.into(),
        harness: harness(id),
        activate: false,
    }
}

fn close_harness(room_id: &str, id: &str) -> C {
    C::CloseHarness {
        room_id: room_id.into(),
        harness_id: id.into(),
    }
}

fn create(r: Room) -> C {
    C::CreateRoom { room: r }
}

fn archive(id: &str) -> C {
    C::ArchiveRoom {
        room_id: id.into(),
        closed_by: None,
    }
}

fn delete(id: &str) -> C {
    C::DeleteRoom { room_id: id.into() }
}

fn archived(mut r: Room) -> Room {
    r.archived = Some(5);
    r
}

fn harness_ids(f: &Fixture, room_id: &str) -> Vec<String> {
    f.store
        .rooms()
        .into_iter()
        .find(|r| r.id == room_id)
        .unwrap()
        .harnesses
        .into_iter()
        .map(|h| h.id)
        .collect()
}

#[test]
fn harness_record_clones_only_the_named_harness() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1", "h2"]), room_with("r2", &["h1"])]);
    assert_eq!(f.store.harness_record("r1", "h2").unwrap().id, "h2");
    assert!(f.store.harness_record("r1", "nope").is_none());
    assert!(f.store.harness_record("nope", "h1").is_none());
}

#[test]
fn two_clients_writing_different_rooms_do_not_erase_each_other() {
    let f = Fixture::with_rooms(&[room("r1")]);
    f.execute("a", vec![create(room("r2"))]);
    f.execute(
        "b",
        vec![
            create(room("r3")),
            C::PatchRoom {
                room_id: "r1".into(),
                expected_revision: 0,
                fields: json!({"task": "updated by b"}).as_object().unwrap().clone(),
            },
        ],
    );
    f.store.flush().unwrap();

    let loaded = f.db.load_all().unwrap().rooms;
    let got: Vec<(&str, &str)> = loaded
        .iter()
        .map(|r| (r.id.as_str(), r.task.as_str()))
        .collect();
    assert_eq!(got, [("r1", "updated by b"), ("r2", ""), ("r3", "")]);
}

#[test]
fn a_harness_add_and_a_room_rename_on_the_same_room_both_survive() {
    for harness_first in [true, false] {
        let f = Fixture::with_rooms(&[room("r1")]);
        if harness_first {
            f.execute("a", vec![add_harness("r1", "h2")]);
            f.execute("b", vec![rename("r1", "from b")]);
        } else {
            f.execute("b", vec![rename("r1", "from b")]);
            f.execute("a", vec![add_harness("r1", "h2")]);
        }
        f.store.flush().unwrap();
        let r1 = f.db.load_all().unwrap().rooms.remove(0);
        assert_eq!(r1.name, "from b");
        assert_eq!(
            r1.harnesses
                .iter()
                .map(|h| h.id.as_str())
                .collect::<Vec<_>>(),
            ["h2"]
        );
    }
}

#[test]
fn removing_every_room_after_fill_is_allowed_and_persists() {
    let f = Fixture::with_rooms(&[archived(room("r1")), archived(room("r2"))]);
    let o = f.execute("a", vec![delete("r1"), delete("r2")]);
    assert!(o.refused.is_empty());
    assert!(f.store.rooms().is_empty());
    assert_eq!(f.disk_ids().len(), 0);
}

#[test]
fn quarantined_row_is_not_resurrected_by_commands() {
    let f = Fixture::unfilled();
    f.db.write_room_rows(&[room("r1"), room("r2")], &[], None)
        .unwrap();
    f.db.corrupt_room_for_test("r2");
    let out = f.db.load_all().unwrap();
    assert_eq!(out.skipped.len(), 1);
    f.store.fill(out.rooms).unwrap();

    let o = f.execute("a", vec![rename("r2", "ghost"), add_harness("r2", "h")]);
    assert_eq!(refusals(&o), [(0, "unknown_room"), (1, "unknown_room")]);
    f.store.flush().unwrap();
    assert_eq!(f.disk_ids(), ["r1"]);
    let quarantined: i64 = f
        .raw()
        .query_row("SELECT COUNT(*) FROM sessions_quarantine", [], |r| r.get(0))
        .unwrap();
    assert_eq!(quarantined, 1);
}

#[test]
fn rows_a_batch_did_not_touch_are_byte_identical() {
    let f = Fixture::with_rooms(&[room("r1"), room("r2"), room("r3")]);
    // A blob the typed round trip would rewrite: odd spacing plus a key
    // `Room` does not know. Only a row that is never re-serialized keeps it.
    let odd = r#"{  "id":"r2","name":"room r2","task":"","status":"idle","badge":0,"harnesses":[],"activeHarnessId":"","futureField":{"x":1}  }"#;
    f.raw()
        .execute("UPDATE sessions SET data = ?1 WHERE id = 'r2'", [odd])
        .unwrap();
    let r3_before = f.disk_data("r3").unwrap();

    f.execute("a", vec![rename("r1", "renamed"), create(room("r4"))]);
    f.store.flush().unwrap();

    assert_eq!(f.disk_data("r2").as_deref(), Some(odd));
    assert_eq!(f.disk_data("r3").unwrap(), r3_before);
    assert_eq!(f.disk_ids(), ["r1", "r2", "r3", "r4"]);
}

#[test]
fn every_refusal_rule_reports_its_reason() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1"])]);
    let o = f.execute(
        "a",
        vec![
            create(room("r1")),
            rename("nope", "x"),
            delete("nope"),
            add_harness("nope", "h"),
            close_harness("nope", "h1"),
            close_harness("r1", "nope"),
            C::ReorderHarnesses {
                room_id: "nope".into(),
                harness_ids: ids(&["h1"]),
            },
        ],
    );
    assert_eq!(
        refusals(&o),
        [
            (0, "exists"),
            (1, "unknown_room"),
            (2, "unknown_room"),
            (3, "unknown_room"),
            (4, "unknown_room"),
            (5, "absent"),
            (6, "unknown_room"),
        ]
    );
    // Refused commands changed nothing.
    assert_eq!(f.store_ids(), ["r1"]);
    assert_eq!(harness_ids(&f, "r1"), ["h1"]);
}

#[test]
fn a_batch_where_everything_was_refused_emits_no_event_and_writes_nothing() {
    let f = Fixture::with_rooms(&[room("r1")]);
    let before = f.disk_rows();
    let o = f.execute("a", vec![create(room("r1")), delete("nope")]);
    assert_eq!(o.refused.len(), 2);
    assert!(f.events().is_empty());
    assert_eq!(f.disk_rows(), before);
}

#[test]
fn refused_indexes_are_right_in_a_mixed_batch() {
    let f = Fixture::with_rooms(&[room("r1")]);
    let o = f.execute(
        "a",
        vec![
            create(room("r2")), // 0 ok
            create(room("r2")), // 1 exists
            archive("r2"),      // 2 ok
            delete("r2"),       // 3 ok
            delete("r2"),       // 4 unknown_room
            rename("r1", "x"),  // 5 ok
            rename("r2", "x"),  // 6 unknown_room
        ],
    );
    assert_eq!(
        refusals(&o),
        [(1, "exists"), (4, "unknown_room"), (6, "unknown_room")]
    );
    assert_eq!(f.store_ids(), ["r1"]);
    assert_eq!(f.events().len(), 1);
}

#[test]
fn reorder_rooms_listed_first_unknown_ignored_unlisted_keep_order() {
    let f = Fixture::with_rooms(&[room("a"), room("b"), room("c"), room("d"), room("e")]);
    f.execute(
        "x",
        vec![C::ReorderRooms {
            room_ids: ids(&["d", "ghost", "b"]),
        }],
    );
    assert_eq!(f.store_ids(), ["d", "b", "a", "c", "e"]);
    let (_, changes) = f.only_event();
    assert_eq!(changes, ["order:d,b,a,c,e"]);
    // Order reached sqlite (structural).
    assert_eq!(f.disk_ids(), ["d", "b", "a", "c", "e"]);
}

#[test]
fn reorder_harnesses_listed_first_unknown_ignored_unlisted_keep_order() {
    let f = Fixture::with_rooms(&[room_with("r1", &["a", "b", "c", "d"]), room("r2")]);
    f.execute(
        "x",
        vec![C::ReorderHarnesses {
            room_id: "r1".into(),
            harness_ids: ids(&["c", "ghost", "a"]),
        }],
    );
    assert_eq!(harness_ids(&f, "r1"), ["c", "a", "b", "d"]);
    // Only a roomPut: harness order is not room order.
    let (_, changes) = f.only_event();
    assert_eq!(changes, ["put:r1"]);
    assert_eq!(
        f.disk_room("r1").unwrap().harnesses.len(),
        4,
        "structural, so persisted"
    );
    assert_eq!(
        f.disk_room("r1")
            .unwrap()
            .harnesses
            .iter()
            .map(|h| h.id.clone())
            .collect::<Vec<_>>(),
        ["c", "a", "b", "d"]
    );
}

#[test]
fn one_event_per_batch_echoes_origin_with_deduped_final_state() {
    let f = Fixture::with_rooms(&[room("r1"), room("r2")]);
    f.execute(
        "client-7",
        vec![
            rename("r1", "first"),
            add_harness("r1", "h"),
            rename("r1", "second"),
        ],
    );
    let evs = f.events();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].origin, "client-7");
    // One roomPut for r1 (deduped), carrying the FINAL state, no order.
    assert_eq!(
        evs[0].changes.iter().map(summarize).collect::<Vec<_>>(),
        ["put:r1"]
    );
    let skein_proto::room_mutations::RoomChange::RoomPut { room } = &evs[0].changes[0] else {
        panic!()
    };
    assert_eq!(room.name, "second");
    assert_eq!(room.harnesses.len(), 1);
}

#[test]
fn roomsorder_only_when_a_room_is_created_removed_or_reordered() {
    let f = Fixture::with_rooms(&[room("r1"), room("r2")]);

    // rename / harness edits: no order change.
    f.execute("a", vec![rename("r1", "x")]);
    f.execute("a", vec![add_harness("r1", "h")]);
    f.execute("a", vec![close_harness("r1", "h")]);
    for ev in f.events() {
        assert!(
            ev.changes
                .iter()
                .all(|c| !summarize(c).starts_with("order:")),
            "unexpected order change"
        );
    }

    let shapes = |rooms: &[Room], cs: Vec<C>| {
        let f2 = Fixture::with_rooms(rooms);
        f2.execute("a", cs);
        f2.only_event().1
    };
    let two = [room("r1"), room("r2")];
    assert_eq!(
        shapes(&two, vec![create(room("r3"))]),
        ["put:r3", "order:r1,r2,r3"]
    );
    assert_eq!(
        shapes(&[archived(room("r1")), room("r2")], vec![delete("r1")]),
        ["removed:r1", "order:r2"]
    );
    assert_eq!(
        shapes(
            &two,
            vec![C::ReorderRooms {
                room_ids: ids(&["r2"])
            }]
        ),
        ["order:r2,r1"]
    );
}

#[test]
fn created_then_removed_in_one_batch_ends_absent() {
    let f = Fixture::with_rooms(&[room("r1")]);
    let o = f.execute(
        "a",
        vec![create(room("tmp")), archive("tmp"), delete("tmp")],
    );
    assert!(o.refused.is_empty());
    assert_eq!(f.store_ids(), ["r1"]);
    let (_, changes) = f.only_event();
    assert!(!changes.contains(&"put:tmp".to_owned()));
    assert_eq!(f.disk_ids(), ["r1"]);
}

#[test]
fn removed_then_recreated_in_one_batch_ends_present() {
    let f = Fixture::with_rooms(&[archived(room("r1")), room("r2")]);
    let mut again = room("r1");
    again.task = "reborn".into();
    f.execute("a", vec![delete("r1"), create(again)]);
    assert_eq!(f.store_ids(), ["r2", "r1"]);
    let (_, changes) = f.only_event();
    assert!(changes.contains(&"put:r1".to_owned()));
    assert!(!changes.contains(&"removed:r1".to_owned()));
    // Persisted immediately (structural) and not deleted by its own upsert.
    assert_eq!(f.disk_room("r1").unwrap().task, "reborn");
    assert_eq!(f.disk_ids(), ["r2", "r1"]);
}

#[test]
fn removing_a_harness_from_a_room_emits_a_room_put() {
    let f = Fixture::with_rooms(&[room_with("r1", &["h1", "h2"])]);
    f.execute("a", vec![close_harness("r1", "h1")]);
    assert_eq!(harness_ids(&f, "r1"), ["h2"]);
    assert_eq!(f.only_event().1, ["put:r1"]);
}
