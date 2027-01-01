use super::*;
use crate::db::harness_log::action_kind;
use tempfile::TempDir;

#[test]
fn schema_is_idempotent_across_open_calls() {
    // Open the same path twice — the second `Database::open`
    // must not fail on `CREATE TABLE IF NOT EXISTS`.
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("test.db");
    let _db1 = Database::open(&path).unwrap();
    let db2 = Database::open(&path).unwrap();
    db2.record_harness_event("h1", "r1", "running", "idle", 100, false, None)
        .unwrap();
    assert_eq!(
        db2.recent_harness_events_by_harness("h1", 0, 10)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn open_runs_wal_with_synchronous_normal() {
    // #638: FULL (the default) fsyncs every commit under the single
    // connection lock; NORMAL is the WAL-safe setting.
    let dir = TempDir::new().unwrap();
    let db = Database::open(&dir.path().join("test.db")).unwrap();
    let conn = db.conn.lock();
    let sync: i64 = conn
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .unwrap();
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sync, 1, "synchronous should be NORMAL");
    assert_eq!(mode, "wal");
}

#[test]
fn action_schema_is_idempotent_across_open_calls() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("test.db");
    let _db1 = Database::open(&path).unwrap();
    let db2 = Database::open(&path).unwrap();
    db2.record_harness_action("h1", "r1", 100, action_kind::TOOL_CALL, "{}", None, None)
        .unwrap();
    assert_eq!(
        db2.recent_harness_actions_by_harness("h1", 0, 10)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn harness_kind_column_is_added_to_a_legacy_actions_table() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("legacy.db");
    {
        // The table exactly as it was before #538.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "CREATE TABLE harness_actions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                harness_id TEXT NOT NULL,
                room_id TEXT NOT NULL,
                timestamp_ms INTEGER NOT NULL,
                kind TEXT NOT NULL,
                payload TEXT NOT NULL,
                source TEXT
            )",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO harness_actions (harness_id, room_id, timestamp_ms, kind, payload)              VALUES ('h1', 'r1', 50, 'tool_call', '{}')",
            [],
        )
        .unwrap();
    }
    let db = Database::open(&path).unwrap();
    let rows = db.recent_harness_actions_by_harness("h1", 0, 10).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].harness_kind, None);
    db.record_harness_action(
        "h1",
        "r1",
        100,
        action_kind::TOOL_CALL,
        "{}",
        None,
        Some("claude"),
    )
    .unwrap();
    drop(db);

    // A second setup over the migrated file is a no-op, rows intact.
    let db = Database::open(&path).unwrap();
    let rows = db.recent_harness_actions_by_harness("h1", 0, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].harness_kind.as_deref(), Some("claude"));
    assert_eq!(rows[1].harness_kind, None);
}

#[test]
fn mail_columns_are_added_to_a_legacy_messages_table() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("legacy.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE harness_messages (
                id TEXT PRIMARY KEY,
                room_id TEXT NOT NULL,
                harness_id TEXT NOT NULL,
                from_room_id TEXT NOT NULL,
                from_harness_id TEXT,
                body TEXT NOT NULL,
                created_ms INTEGER NOT NULL,
                read_ms INTEGER
            );
            INSERT INTO harness_messages
                VALUES ('m1', 'r1', 'h1', 'r2', NULL, 'hi', 1, NULL);",
        )
        .unwrap();
    }
    let _first = Database::open(&path).unwrap();
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.all_harness_messages("r1", "h1").unwrap(),
        vec![crate::db::HarnessMessageRow {
            id: "m1".into(),
            room_id: "r1".into(),
            harness_id: "h1".into(),
            from_room_id: "r2".into(),
            body: "hi".into(),
            created_ms: 1,
            ..Default::default()
        }]
    );
}

#[test]
fn a_mailbox_from_before_linked_daemons_gets_the_peer_index_and_works() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("legacy.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE harness_messages (
                id TEXT PRIMARY KEY,
                room_id TEXT NOT NULL,
                harness_id TEXT NOT NULL,
                from_room_id TEXT NOT NULL,
                from_harness_id TEXT,
                body TEXT NOT NULL,
                created_ms INTEGER NOT NULL,
                read_ms INTEGER
            );
            INSERT INTO harness_messages VALUES
                ('old', 'r2', 'h2', 'r1', NULL, 'kept', 1, NULL);",
        )
        .unwrap();

    let db = Database::open(&path).unwrap();
    let indexed: i64 = db
        .conn
        .lock()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'index' AND name = 'idx_harness_messages_peer'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexed, 1);
    let from_peer = crate::db::HarnessMessageRow {
        id: "new".into(),
        room_id: "r2".into(),
        harness_id: "h2".into(),
        from_room_id: "r1".into(),
        body: "over a link".into(),
        from_daemon_id: Some("d1".into()),
        ..Default::default()
    };
    let caps = crate::db::PeerMailCaps {
        unread: 50,
        per_minute: 120,
        bytes_per_day: 1 << 20,
    };
    db.store_peer_message(&from_peer, caps, 2).unwrap();
    let ids: Vec<_> = db
        .unread_harness_messages("r2", "h2")
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, ["old", "new"]);
}

#[test]
fn the_kind_column_is_added_to_a_legacy_devices_table() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("legacy.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE devices (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                created_ms INTEGER NOT NULL,
                last_used_ms INTEGER,
                expires_ms INTEGER,
                revoked_ms INTEGER
            );
            INSERT INTO devices VALUES ('d1', 'phone', 'hash', 1, NULL, NULL, NULL);",
        )
        .unwrap();
    }
    let first = Database::open(&path).unwrap();
    assert_eq!(first.list_devices().unwrap()[0].kind, None);
    drop(first);
    // A second setup over the migrated file is a no-op, the row intact.
    let db = Database::open(&path).unwrap();
    assert_eq!(db.list_devices().unwrap()[0].name, "phone");
}
