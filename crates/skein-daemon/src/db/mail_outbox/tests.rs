use super::{NewOutboxMessage, OutboxRecipient, OutboxState};
use crate::db::Database;
use crate::db::test_support::fresh_db;

fn queue(db: &Database, id: &str, daemon: &str, to: &str, created_ms: i64) {
    db.insert_outbox_message(&NewOutboxMessage {
        id: id.into(),
        to_daemon_id: daemon.into(),
        to_id: to.into(),
        from_room_id: "r1".into(),
        body: "hi".into(),
        created_ms,
        expires_ms: created_ms + 1000,
        ..Default::default()
    })
    .unwrap();
}

fn head(db: &Database) -> Option<String> {
    db.oldest_queued_outbox_message("d1", "r2")
        .unwrap()
        .map(|r| r.message.id)
}

fn counts(db: &Database, id: &str) -> (i64, i64) {
    let row = db.outbox_message(id).unwrap().unwrap();
    (row.attempts, row.unanswered)
}

#[test]
fn order_is_seq_not_the_clock() {
    let (_dir, db) = fresh_db();
    queue(&db, "c", "d1", "r2", 100);
    queue(&db, "b", "d1", "r2", 100);
    queue(&db, "a", "d1", "r2", 10);
    for expected in ["c", "b", "a"] {
        assert_eq!(head(&db).as_deref(), Some(expected));
        assert!(db.mark_outbox_failed(expected, "no").unwrap());
    }
    assert_eq!(head(&db), None);
}

#[test]
fn queued_daemons_recipients_and_sent_count() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", "r2", 10);
    queue(&db, "b", "d1", "r2", 20);
    queue(&db, "c", "d1", "r3", 30);
    queue(&db, "d", "d2", "r2", 40);
    assert_eq!(db.outbox_queued_daemons().unwrap(), ["d1", "d2"]);
    assert_eq!(db.outbox_queued_recipients("d1").unwrap(), ["r2", "r3"]);
    assert!(db.mark_outbox_failed("d", "no").unwrap());
    assert_eq!(db.outbox_queued_daemons().unwrap(), ["d1"]);
    // Every state counts.
    assert_eq!(db.outbox_messages_sent_since("r1", 20).unwrap(), 3);
    assert_eq!(db.outbox_messages_sent_since("r9", 0).unwrap(), 0);
}

#[test]
fn an_attempt_never_sent_leaves_no_trace_but_its_count() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", "r2", 10);
    assert!(db.begin_outbox_attempt("a").unwrap());
    assert!(db.outbox_attempt_unanswered("a", "deadline").unwrap());

    assert!(db.begin_outbox_attempt("a").unwrap());
    assert!(db.outbox_attempt_unsent("a").unwrap());
    assert_eq!(counts(&db, "a"), (2, 1));
    let row = db.outbox_message("a").unwrap().unwrap();
    assert_eq!(row.last_error.as_deref(), Some("deadline"));
}

#[test]
fn unanswered_keeps_the_trace_of_an_attempt_with_no_answer() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", "r2", 10);
    assert!(db.begin_outbox_attempt("a").unwrap());
    assert_eq!(counts(&db, "a"), (1, 1));
    assert!(db.outbox_attempt_settled("a", "inbox_full").unwrap());
    assert_eq!(counts(&db, "a"), (1, 0));

    assert!(db.begin_outbox_attempt("a").unwrap());
    assert!(db.outbox_attempt_unanswered("a", "deadline").unwrap());
    assert_eq!(counts(&db, "a"), (2, 1));

    assert!(db.begin_outbox_attempt("a").unwrap());
    let to = OutboxRecipient {
        room_id: Some("r2".into()),
        harness_id: Some("h2".into()),
        room_name: Some("room".into()),
        harness_name: Some("harness".into()),
    };
    assert!(db.mark_outbox_delivered("a", 99, &to).unwrap());
    let row = db.outbox_message("a").unwrap().unwrap();
    assert_eq!((row.attempts, row.unanswered), (3, 1));
    assert_eq!(row.state, OutboxState::Delivered);
    assert_eq!(row.delivered_ms, Some(99));
    assert_eq!(row.last_error.as_deref(), Some("deadline"));
    assert_eq!(row.recipient, to);

    queue(&db, "b", "d1", "r2", 10);
    assert!(db.begin_outbox_attempt("b").unwrap());
    assert!(db.mark_outbox_failed("b", "archived").unwrap());
    let row = db.outbox_message("b").unwrap().unwrap();
    assert_eq!((row.attempts, row.unanswered), (1, 0));
    assert_eq!(row.state, OutboxState::Failed);
    assert_eq!(row.last_error.as_deref(), Some("archived"));
}

#[test]
fn only_a_queued_row_changes() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", "r2", 10);
    assert!(db.mark_outbox_failed("a", "archived").unwrap());
    let before = db.outbox_message("a").unwrap();
    let to = OutboxRecipient::default();
    assert!(!db.begin_outbox_attempt("a").unwrap());
    assert!(!db.outbox_attempt_settled("a", "x").unwrap());
    assert!(!db.outbox_attempt_unanswered("a", "x").unwrap());
    assert!(!db.mark_outbox_delivered("a", 1, &to).unwrap());
    assert!(!db.mark_outbox_failed("a", "x").unwrap());
    assert!(!db.begin_outbox_attempt("missing").unwrap());
    assert_eq!(db.outbox_message("a").unwrap(), before);
}
