use super::{LocalInsert, OutboxCaps, OutboxInsert, SendRate};
use crate::db::test_support::fresh_db;
use crate::db::{Database, HarnessMessageRow, NewOutboxMessage};

const RATE: SendRate = SendRate {
    limit: 3,
    window_ms: 100,
};
const ROOMY: OutboxCaps = OutboxCaps {
    rate: SendRate {
        limit: 1000,
        window_ms: 100,
    },
    queued_per_daemon: 1000,
    queued_per_room: 1000,
};

fn outbound(id: &str, daemon: &str, room: &str) -> NewOutboxMessage {
    NewOutboxMessage {
        id: id.into(),
        to_daemon_id: daemon.into(),
        to_id: "r2".into(),
        from_room_id: room.into(),
        body: "hi".into(),
        ..Default::default()
    }
}

fn local(id: &str, from_room: &str, to_harness: &str, created_ms: i64) -> HarnessMessageRow {
    HarnessMessageRow {
        id: id.into(),
        room_id: "r2".into(),
        harness_id: to_harness.into(),
        from_room_id: from_room.into(),
        body: "hi".into(),
        created_ms,
        ..Default::default()
    }
}

fn queue(db: &Database, m: &NewOutboxMessage, caps: OutboxCaps, now: i64) -> OutboxInsert {
    db.insert_outbox_message_capped(m, &caps, now, 50).unwrap()
}

fn send(db: &Database, m: &HarnessMessageRow, unread_cap: i64) -> LocalInsert {
    db.insert_local_message_capped(m, RATE, unread_cap).unwrap()
}

#[test]
fn a_queued_row_gets_its_times_from_the_insert() {
    let (_dir, db) = fresh_db();
    let stale = NewOutboxMessage {
        created_ms: 1,
        expires_ms: 2,
        ..outbound("a", "d1", "r1")
    };
    assert_eq!(queue(&db, &stale, ROOMY, 500), OutboxInsert::Queued);
    let row = db.outbox_message("a").unwrap().unwrap();
    assert_eq!((row.message.created_ms, row.message.expires_ms), (500, 550));
}

#[test]
fn each_outbox_cap_refuses_at_its_limit_and_stores_nothing() {
    let (_dir, db) = fresh_db();
    for id in ["a", "b"] {
        queue(&db, &outbound(id, "d1", "r1"), ROOMY, 1000);
    }
    let rate = OutboxCaps {
        rate: SendRate {
            limit: 2,
            window_ms: 100,
        },
        ..ROOMY
    };
    let daemon = OutboxCaps {
        queued_per_daemon: 2,
        ..ROOMY
    };
    let room = OutboxCaps {
        queued_per_room: 2,
        ..ROOMY
    };
    for (caps, refusal) in [
        (rate, OutboxInsert::RateLimited(2)),
        (daemon, OutboxInsert::DaemonQueueFull(2)),
        (room, OutboxInsert::RoomQueueFull(2)),
    ] {
        assert_eq!(queue(&db, &outbound("c", "d1", "r1"), caps, 1000), refusal);
        assert!(db.outbox_message("c").unwrap().is_none());
    }
    // Another room, another daemon, and after the window.
    assert_eq!(
        queue(&db, &outbound("d", "d1", "r9"), room, 1000),
        OutboxInsert::Queued
    );
    assert_eq!(
        queue(&db, &outbound("e", "d2", "r9"), daemon, 1000),
        OutboxInsert::Queued
    );
    assert_eq!(
        queue(&db, &outbound("f", "d1", "r1"), rate, 1101),
        OutboxInsert::Queued
    );
    // Finished rows free the queue.
    for id in ["a", "b", "f"] {
        assert!(db.mark_outbox_failed(id, "no").unwrap());
    }
    assert_eq!(
        queue(&db, &outbound("g", "d1", "r1"), room, 1101),
        OutboxInsert::Queued
    );
}

#[test]
fn each_local_cap_refuses_at_its_limit_and_stores_nothing() {
    let (_dir, db) = fresh_db();
    assert_eq!(
        send(&db, &local("a", "r1", "h1", 1000), 2),
        LocalInsert::Stored
    );
    assert_eq!(
        send(&db, &local("b", "r1", "h1", 1000), 2),
        LocalInsert::Stored
    );
    assert_eq!(
        send(&db, &local("c", "r9", "h1", 1000), 2),
        LocalInsert::InboxFull(2)
    );
    assert_eq!(
        send(&db, &local("d", "r1", "h2", 1000), 2),
        LocalInsert::Stored
    );
    // Rate is checked before the inbox.
    assert_eq!(
        send(&db, &local("e", "r1", "h1", 1000), 2),
        LocalInsert::RateLimited(3)
    );
    for id in ["c", "e"] {
        assert!(db.harness_message_by_id(id).unwrap().is_none());
    }
}

#[test]
fn local_and_outbox_sends_count_together_and_notices_do_not() {
    let (_dir, db) = fresh_db();
    let notice = HarnessMessageRow {
        notice: Some("undeliverable".into()),
        ..local("n", "r1", "h1", 1000)
    };
    db.insert_harness_message(&notice).unwrap();
    // A peer's room may have the same id; it is another room.
    let peer = HarnessMessageRow {
        from_daemon_id: Some("d1".into()),
        ..local("p", "r1", "h9", 1000)
    };
    db.insert_harness_message(&peer).unwrap();
    let caps = OutboxCaps {
        rate: RATE,
        ..ROOMY
    };
    // The notice takes no place in the inbox either.
    assert_eq!(
        send(&db, &local("a", "r1", "h1", 1000), 1),
        LocalInsert::Stored
    );
    assert_eq!(
        queue(&db, &outbound("b", "d1", "r1"), caps, 1000),
        OutboxInsert::Queued
    );
    assert_eq!(
        queue(&db, &outbound("c", "d1", "r1"), caps, 1000),
        OutboxInsert::Queued
    );
    assert_eq!(
        queue(&db, &outbound("d", "d1", "r1"), caps, 1000),
        OutboxInsert::RateLimited(3)
    );
    assert_eq!(
        send(&db, &local("e", "r1", "h2", 1000), 100),
        LocalInsert::RateLimited(3)
    );
}

#[test]
fn concurrent_sends_stop_exactly_at_the_cap() {
    let (_dir, db) = fresh_db();
    let caps = OutboxCaps {
        rate: SendRate {
            limit: 30,
            window_ms: 100,
        },
        ..ROOMY
    };
    std::thread::scope(|s| {
        for i in 0..100 {
            let db = &db;
            s.spawn(move || {
                if i % 2 == 0 {
                    queue(db, &outbound(&format!("o{i}"), "d1", "r1"), caps, 1000);
                } else {
                    let m = local(&format!("l{i}"), "r1", "h1", 1000);
                    db.insert_local_message_capped(&m, caps.rate, 100).unwrap();
                }
            });
        }
    });
    let stored = db.harness_messages_sent_since("r1", 0).unwrap()
        + db.outbox_messages_sent_since("r1", 0).unwrap();
    assert_eq!(stored, 30);
}
