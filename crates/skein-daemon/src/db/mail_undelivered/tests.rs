use super::{NoticeTo, OutboxEnd, QueuedRoute};
use crate::db::test_support::fresh_db;
use crate::db::{Database, NewOutboxMessage, OutboxState};

/// Queued the way a daemon built from #1111 did.
fn queue(db: &Database, id: &str, daemon: &str, created_ms: i64) {
    db.insert_outbox_message(&NewOutboxMessage {
        id: id.into(),
        to_daemon_id: daemon.into(),
        to_id: "r2".into(),
        from_room_id: "r1".into(),
        from_harness_id: Some("h1".into()),
        body: "hi".into(),
        created_ms,
        expires_ms: created_ms + 100,
        ..Default::default()
    })
    .unwrap();
}

fn body(maybe: bool) -> String {
    format!("maybe={maybe}")
}

const TO: NoticeTo<'static> = NoticeTo {
    room_id: "r1",
    harness_id: "h1",
    body: &body,
};

const FAILED: OutboxEnd<'static> = OutboxEnd::Failed { code: "archived" };

fn bodies(db: &Database) -> Vec<String> {
    db.all_harness_messages("r1", "h1")
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect()
}

#[test]
fn ending_a_row_writes_its_notice_once() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", 10);
    assert!(
        db.end_outbox_message("a", FAILED, false, Some(TO), 500)
            .unwrap()
    );
    assert!(
        !db.end_outbox_message("a", FAILED, false, Some(TO), 501)
            .unwrap()
    );
    assert!(
        !db.end_outbox_message("a", OutboxEnd::Expired, false, Some(TO), 502)
            .unwrap()
    );
    let row = db.outbox_message("a").unwrap().unwrap();
    assert_eq!(row.state, OutboxState::Failed);
    assert_eq!(row.last_error.as_deref(), Some("archived"));

    let notices = db.all_harness_messages("r1", "h1").unwrap();
    assert_eq!(notices.len(), 1);
    let n = &notices[0];
    assert_eq!(n.notice.as_deref(), Some("undeliverable"));
    assert_eq!(n.about_message_id.as_deref(), Some("a"));
    assert_eq!((n.from_room_id.as_str(), n.created_ms), ("r1", 500));
    assert_eq!((&n.from_harness_id, &n.from_daemon_id), (&None, &None));
    assert_eq!((n.read_ms, n.body.as_str()), (None, "maybe=false"));
    assert!(uuid::Uuid::parse_str(&n.id).is_ok());
}

#[test]
fn the_notice_says_whether_an_attempt_is_still_unanswered() {
    let (_dir, db) = fresh_db();
    // The attempt just answered was the only one.
    queue(&db, "a", "d1", 10);
    assert!(db.begin_outbox_attempt("a").unwrap());
    assert!(
        db.end_outbox_message("a", FAILED, true, Some(TO), 1)
            .unwrap()
    );
    // An earlier attempt got no answer.
    queue(&db, "b", "d1", 10);
    assert!(db.begin_outbox_attempt("b").unwrap());
    assert!(db.begin_outbox_attempt("b").unwrap());
    assert!(
        db.end_outbox_message("b", FAILED, true, Some(TO), 2)
            .unwrap()
    );
    // Not answered: nothing is settled.
    queue(&db, "c", "d1", 10);
    assert!(db.begin_outbox_attempt("c").unwrap());
    assert!(
        db.end_outbox_message("c", OutboxEnd::Expired, false, Some(TO), 3)
            .unwrap()
    );
    assert_eq!(bodies(&db), ["maybe=false", "maybe=true", "maybe=true"]);
    for (id, unanswered) in [("a", 0), ("b", 1), ("c", 1)] {
        assert_eq!(
            db.outbox_message(id).unwrap().unwrap().unanswered,
            unanswered
        );
    }
}

#[test]
fn an_expired_row_keeps_its_last_error_and_no_recipient_means_no_notice() {
    let (_dir, db) = fresh_db();
    queue(&db, "a", "d1", 10);
    assert!(db.begin_outbox_attempt("a").unwrap());
    assert!(db.outbox_attempt_settled("a", "inbox_full").unwrap());
    assert!(
        db.end_outbox_message("a", OutboxEnd::Expired, false, None, 500)
            .unwrap()
    );
    let row = db.outbox_message("a").unwrap().unwrap();
    assert_eq!(row.state, OutboxState::Expired);
    assert_eq!(row.last_error.as_deref(), Some("inbox_full"));
    assert_eq!(bodies(&db).len(), 0);
}

#[test]
fn queued_rows_are_found_by_expiry_and_by_daemon() {
    let (_dir, db) = fresh_db();
    queue(&db, "b", "d1", 10);
    queue(&db, "a", "d2", 10);
    queue(&db, "c", "d1", 11);
    queue(&db, "done", "d1", 1);
    assert!(db.mark_outbox_failed("done", "no").unwrap());
    let ids = |rows: Vec<QueuedRoute>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(db.expired_outbox_messages(109).unwrap().len(), 0);
    assert_eq!(ids(db.expired_outbox_messages(110).unwrap()), ["b", "a"]);
    assert_eq!(
        ids(db.queued_outbox_messages_for("d1").unwrap()),
        ["b", "c"]
    );
    assert_eq!(
        db.queued_outbox_messages_for("d2").unwrap(),
        [QueuedRoute {
            id: "a".into(),
            to_daemon_id: "d2".into(),
            to_id: "r2".into(),
            from_room_id: "r1".into(),
            from_harness_id: Some("h1".into()),
        }]
    );
}

#[test]
fn purge_leaves_queued_and_young_rows() {
    let (_dir, db) = fresh_db();
    queue(&db, "old", "d1", 10);
    queue(&db, "old-queued", "d1", 10);
    queue(&db, "young", "d1", 20);
    for id in ["old", "young"] {
        assert!(db.end_outbox_message(id, FAILED, false, None, 30).unwrap());
    }
    assert_eq!(db.purge_finished_outbox_messages(20).unwrap(), 1);
    assert!(db.outbox_message("old").unwrap().is_none());
    assert!(db.outbox_message("old-queued").unwrap().is_some());
    assert!(db.outbox_message("young").unwrap().is_some());
}
