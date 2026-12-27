use super::{PeerMailCaps, PeerMailInsert, RECENT_BYTES_SQL, RECENT_COUNT_SQL};
use crate::db::test_support::fresh_db;
use crate::db::{Database, HarnessMessageRow, HistoryQuery, HistoryRow};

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

/// Only the unread cap bites.
fn unread(unread: i64) -> PeerMailCaps {
    PeerMailCaps {
        unread,
        per_minute: i64::MAX,
        bytes_per_day: i64::MAX,
    }
}

fn stored(db: &Database, m: &HarnessMessageRow, now: i64) -> HarnessMessageRow {
    match db.store_peer_message(m, unread(100), now).unwrap() {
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
        db.store_peer_message(&msg("m1", "d1"), unread(1), 90)
            .unwrap(),
        PeerMailInsert::AlreadyStored(first)
    );
    assert_eq!(
        db.store_peer_message(&msg("m2", "d1"), unread(1), 90)
            .unwrap(),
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
            db.store_peer_message(&msg(id, "d1"), unread(0), 2).unwrap(),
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
    assert!(db.store_peer_message(&local, unread(100), 1).is_err());
}

#[test]
fn a_clock_step_back_keeps_the_peers_order() {
    let (_dir, db) = fresh_db();
    stored(&db, &msg("z-first", "d1"), 100);
    assert_eq!(stored(&db, &msg("a-second", "d1"), 40).created_ms, 101);
    assert_eq!(stored(&db, &msg("0-third", "d1"), 40).created_ms, 102);
    // Another peer keeps the receiver's own time.
    assert_eq!(stored(&db, &msg("other", "d2"), 40).created_ms, 40);
    let order: Vec<String> = db
        .unread_harness_messages("r2", "h2")
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(order, ["other", "z-first", "a-second", "0-third"]);

    let history = |after: Option<(i64, &str)>| -> Vec<String> {
        db.harness_message_history(&HistoryQuery {
            room_id: "r2",
            harness_id: Some("h2"),
            inbound: true,
            after_ms: after.map(|a| a.0),
            after_id: after.map(|a| a.1),
            limit: 10,
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .map(|row| match row {
            HistoryRow::Local(m) => m.id,
            HistoryRow::Sent(row) => panic!("{row:?}"),
        })
        .collect()
    };
    assert_eq!(history(None), ["other", "z-first", "a-second", "0-third"]);
    assert_eq!(history(Some((100, "z-first"))), ["a-second", "0-third"]);
}

fn sized(id: &str, daemon: &str, body: &str) -> HarnessMessageRow {
    HarnessMessageRow {
        body: body.into(),
        ..msg(id, daemon)
    }
}

fn put(db: &Database, m: &HarnessMessageRow, caps: PeerMailCaps, now: i64) -> PeerMailInsert {
    db.store_peer_message(m, caps, now).unwrap()
}

#[test]
fn a_peer_over_the_minute_count_waits_for_the_window() {
    let (_dir, db) = fresh_db();
    let caps = PeerMailCaps {
        per_minute: 120,
        ..unread(1000)
    };
    for n in 0..120 {
        let m = msg(&format!("m{n}"), "d1");
        assert!(matches!(
            put(&db, &m, caps, 1000),
            PeerMailInsert::Stored(_)
        ));
    }
    let next = msg("next", "d1");
    assert_eq!(put(&db, &next, caps, 60_999), PeerMailInsert::RateLimited);
    assert!(db.harness_message_by_id("next").unwrap().is_none());
    assert!(matches!(
        put(&db, &next, caps, 61_000),
        PeerMailInsert::Stored(_)
    ));
}

#[test]
fn the_byte_budget_counts_bytes_over_a_day() {
    let (_dir, db) = fresh_db();
    let caps = PeerMailCaps {
        bytes_per_day: 10,
        ..unread(100)
    };
    // Three characters, six bytes.
    stored(&db, &sized("m1", "d1", "\u{e5}\u{e4}\u{f6}"), 1000);
    let over = sized("m2", "d1", "abcde");
    assert_eq!(put(&db, &over, caps, 2000), PeerMailInsert::RateLimited);
    assert!(db.harness_message_by_id("m2").unwrap().is_none());
    let fills = sized("m3", "d1", "abcd");
    assert!(matches!(
        put(&db, &fills, caps, 2000),
        PeerMailInsert::Stored(_)
    ));
    let one = sized("m4", "d1", "a");
    let day = 24 * 60 * 60 * 1000;
    assert_eq!(put(&db, &one, caps, 999 + day), PeerMailInsert::RateLimited);
    assert!(matches!(
        put(&db, &one, caps, 1000 + day),
        PeerMailInsert::Stored(_)
    ));
}

#[test]
fn the_caps_are_per_peer_and_a_resend_passes_them() {
    let (_dir, db) = fresh_db();
    let caps = PeerMailCaps {
        unread: 100,
        per_minute: 1,
        bytes_per_day: 2,
    };
    db.insert_harness_message(&HarnessMessageRow {
        from_daemon_id: None,
        created_ms: 1000,
        ..sized("local", "d1", "a long local body")
    })
    .unwrap();
    let first = sized("m1", "d1", "ab");
    let row = stored(&db, &first, 1000);
    assert_eq!(
        put(&db, &sized("m2", "d1", "c"), caps, 1000),
        PeerMailInsert::RateLimited
    );
    assert!(matches!(
        put(&db, &sized("m3", "d2", "ab"), caps, 1000),
        PeerMailInsert::Stored(_)
    ));
    assert_eq!(
        put(&db, &first, caps, 1000),
        PeerMailInsert::AlreadyStored(row)
    );
}

#[test]
fn notices_do_not_fill_the_unread_cap() {
    let (_dir, db) = fresh_db();
    db.insert_harness_message(&HarnessMessageRow {
        from_daemon_id: None,
        notice: Some("undeliverable".into()),
        ..msg("notice", "d1")
    })
    .unwrap();
    stored(&db, &msg("m1", "d1"), 1);
    assert_eq!(
        put(&db, &msg("m2", "d1"), unread(1), 1),
        PeerMailInsert::InboxFull
    );
    assert!(matches!(
        put(&db, &msg("m2", "d1"), unread(2), 1),
        PeerMailInsert::Stored(_)
    ));
}

#[test]
fn both_peer_counts_use_the_peer_index() {
    let (_dir, db) = fresh_db();
    let conn = db.conn.lock();
    for sql in [RECENT_COUNT_SQL, RECENT_BYTES_SQL] {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let plan: Vec<String> = stmt
            .query_map(rusqlite::params!["d1", 0], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plan.iter().any(|p| p.contains("idx_harness_messages_peer")),
            "{plan:?}"
        );
    }
}
