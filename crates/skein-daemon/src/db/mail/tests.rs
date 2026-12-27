use crate::db::HarnessMessageRow;
use crate::db::test_support::fresh_db;

/// A message to `r2`/`h2` from room `r1`, on `daemon` (`None` = local).
fn msg(id: &str, daemon: Option<&str>, created_ms: i64) -> HarnessMessageRow {
    HarnessMessageRow {
        id: id.into(),
        room_id: "r2".into(),
        harness_id: "h2".into(),
        from_room_id: "r1".into(),
        from_harness_id: Some("h1".into()),
        body: format!("status: {id}"),
        created_ms,
        from_daemon_id: daemon.map(Into::into),
        ..Default::default()
    }
}

fn ids(rows: &[HarnessMessageRow]) -> Vec<&str> {
    rows.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn every_column_round_trips() {
    let (_dir, db) = fresh_db();
    let row = HarnessMessageRow {
        read_ms: Some(9),
        sent_ms: Some(3),
        from_room_name: Some("room".into()),
        from_harness_name: Some("harness".into()),
        notice: Some("undeliverable".into()),
        about_message_id: Some("m0".into()),
        ..msg("m1", Some("d1"), 5)
    };
    db.insert_harness_message(&row).unwrap();
    assert_eq!(db.harness_message_by_id("m1").unwrap(), Some(row));
}

#[test]
fn sender_queries_keep_a_peer_room_apart_from_the_local_one() {
    let (_dir, db) = fresh_db();
    db.insert_harness_message(&msg("local", None, 10)).unwrap();
    db.insert_harness_message(&msg("peer", Some("d1"), 20))
        .unwrap();

    assert_eq!(db.harness_messages_sent_since("r1", 0).unwrap(), 1);
    let latest = db.latest_message_from_room("r1", "r2").unwrap().unwrap();
    assert_eq!(latest.id, "local");
    assert_eq!(
        db.latest_status_by_room().unwrap(),
        vec![
            ("d1/r1".into(), "status: peer".into(), 20),
            ("r1".into(), "status: local".into(), 10),
        ]
    );
}

#[test]
fn history_compares_the_pair() {
    let (_dir, db) = fresh_db();
    db.insert_harness_message(&msg("local", None, 10)).unwrap();
    db.insert_harness_message(&msg("peer", Some("d1"), 20))
        .unwrap();
    // The recipient's inbox, filtered by counterpart.
    let inbox = |with: Option<&str>, daemon: Option<&str>| {
        db.harness_message_history("r2", Some("h2"), true, true, with, daemon, None, None, 10)
            .unwrap()
    };
    assert_eq!(ids(&inbox(None, None)), ["local", "peer"]);
    for with in ["r1", "h1"] {
        assert_eq!(ids(&inbox(Some(with), None)), ["local"]);
        assert_eq!(ids(&inbox(Some(with), Some("d1"))), ["peer"]);
        assert_eq!(ids(&inbox(Some(with), Some("d2"))), [""; 0]);
    }
    // The local r1's outbox never holds the peer r1's mail.
    let outbox = |with: Option<&str>, daemon: Option<&str>| {
        db.harness_message_history("r1", Some("h1"), true, true, with, daemon, None, None, 10)
            .unwrap()
    };
    assert_eq!(ids(&outbox(None, None)), ["local"]);
    assert_eq!(ids(&outbox(Some("r2"), None)), ["local"]);
    assert_eq!(ids(&outbox(Some("r2"), Some("d1"))), [""; 0]);
}
