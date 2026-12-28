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
    let latest = db
        .latest_message_from_room(None, "r1", "r2")
        .unwrap()
        .unwrap();
    assert_eq!(latest.id, "local");
    let from = |daemon| {
        db.latest_message_from_room(Some(daemon), "r1", "r2")
            .unwrap()
            .map(|m| m.id)
    };
    assert_eq!(from("d1").as_deref(), Some("peer"));
    assert_eq!(from("d2"), None);
    assert_eq!(
        db.latest_status_by_room().unwrap(),
        vec![
            ("d1/r1".into(), "status: peer".into(), 20),
            ("r1".into(), "status: local".into(), 10),
        ]
    );
}
