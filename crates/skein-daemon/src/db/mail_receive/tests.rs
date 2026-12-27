use super::PeerMailInsert;
use crate::db::test_support::fresh_db;
use crate::db::{Database, HarnessMessageRow};

fn msg(id: &str, daemon: &str) -> HarnessMessageRow {
    HarnessMessageRow {
        id: id.into(),
        room_id: "r2".into(),
        harness_id: "h2".into(),
        from_room_id: "r1".into(),
        body: id.into(),
        sent_ms: Some(1),
        from_daemon_id: Some(daemon.into()),
        ..Default::default()
    }
}

fn stored(db: &Database, m: &HarnessMessageRow, now: i64) -> HarnessMessageRow {
    match db.store_peer_message(m, 100, now).unwrap() {
        PeerMailInsert::Stored(row) => row,
        other => panic!("not stored: {other:?}"),
    }
}

#[test]
fn stores_once_and_answers_a_resend_even_at_the_cap() {
    let (_dir, db) = fresh_db();
    let first = stored(&db, &msg("m1", "d1"), 50);
    assert_eq!((first.created_ms, first.sent_ms), (50, Some(1)));
    assert_eq!(
        db.store_peer_message(&msg("m1", "d1"), 1, 90).unwrap(),
        PeerMailInsert::AlreadyStored(first)
    );
    assert_eq!(
        db.store_peer_message(&msg("m2", "d1"), 1, 90).unwrap(),
        PeerMailInsert::InboxFull
    );
    assert_eq!(db.all_harness_messages("r2", "h2").unwrap().len(), 1);
}

#[test]
fn an_id_of_another_sender_is_a_duplicate() {
    let (_dir, db) = fresh_db();
    let local = HarnessMessageRow {
        from_daemon_id: None,
        ..msg("local", "d1")
    };
    db.insert_harness_message(&local).unwrap();
    stored(&db, &msg("peer", "d2"), 1);
    for id in ["local", "peer"] {
        // Full inbox too: the id is looked at first.
        assert_eq!(
            db.store_peer_message(&msg(id, "d1"), 0, 2).unwrap(),
            PeerMailInsert::Duplicate
        );
    }
}

#[test]
fn a_message_without_a_daemon_is_refused() {
    let (_dir, db) = fresh_db();
    let local = HarnessMessageRow {
        from_daemon_id: None,
        ..msg("m1", "d1")
    };
    assert!(db.store_peer_message(&local, 100, 1).is_err());
}

#[test]
fn a_clock_step_back_keeps_the_peers_order() {
    let (_dir, db) = fresh_db();
    stored(&db, &msg("z-first", "d1"), 100);
    assert_eq!(stored(&db, &msg("a-second", "d1"), 40).created_ms, 100);
    // Another peer keeps the receiver's own time.
    assert_eq!(stored(&db, &msg("other", "d2"), 40).created_ms, 40);
    let order: Vec<String> = db
        .unread_harness_messages("r2", "h2")
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(order, ["other", "z-first", "a-second"]);
}
