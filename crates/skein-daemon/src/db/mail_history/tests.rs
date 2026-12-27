use super::{HistoryQuery, HistoryRow};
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
        body: id.into(),
        created_ms,
        from_daemon_id: daemon.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn history_compares_the_pair() {
    let (_dir, db) = fresh_db();
    db.insert_harness_message(&msg("local", None, 10)).unwrap();
    db.insert_harness_message(&msg("peer", Some("d1"), 20))
        .unwrap();
    let ids = |room: &str, harness: &str, with: Option<&str>, daemon: Option<&str>| {
        db.harness_message_history(&HistoryQuery {
            room_id: room,
            harness_id: Some(harness),
            inbound: true,
            outbound: true,
            with,
            with_daemon: daemon,
            limit: 10,
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .map(|row| match row {
            HistoryRow::Local(m) => m.id,
            HistoryRow::Sent(row) => row.message.id,
        })
        .collect::<Vec<_>>()
    };
    // The recipient's inbox, filtered by counterpart.
    assert_eq!(ids("r2", "h2", None, None), ["local", "peer"]);
    for with in ["r1", "h1"] {
        assert_eq!(ids("r2", "h2", Some(with), None), ["local"]);
        assert_eq!(ids("r2", "h2", Some(with), Some("d1")), ["peer"]);
        assert_eq!(ids("r2", "h2", Some(with), Some("d2")), [""; 0]);
    }
    // The local r1's outbox never holds the peer r1's mail.
    assert_eq!(ids("r1", "h1", None, None), ["local"]);
    assert_eq!(ids("r1", "h1", Some("r2"), None), ["local"]);
    assert_eq!(ids("r1", "h1", Some("r2"), Some("d1")), [""; 0]);
}
