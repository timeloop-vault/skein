use tempfile::TempDir;

use super::{Database, Harness, Room};

pub fn fresh_db() -> (TempDir, Database) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("test.db");
    let db = Database::open(&path).unwrap();
    (dir, db)
}

/// Make every later room write fail: drops the table the rows live in.
#[allow(dead_code)] // used by the rooms-load tests only
pub fn break_room_writes(db: &Database) {
    db.conn
        .lock()
        .execute_batch("DROP TABLE IF EXISTS sessions")
        .unwrap();
}

/// Make every later device write fail: drops the `devices` table.
#[allow(dead_code)] // used by the devices tests only
pub fn break_device_writes(db: &Database) {
    db.conn
        .lock()
        .execute_batch("DROP TABLE IF EXISTS devices")
        .unwrap();
}

/// Undo `break_room_writes`: the table is back, empty.
#[allow(dead_code)] // used by the rooms-load tests only
pub fn repair_room_writes(db: &Database) {
    Database::init_schema(&db.conn.lock()).unwrap();
}

#[allow(dead_code)] // used by the db tests only, not by the `test-support` feature
pub(super) fn room(id: &str) -> Room {
    Room {
        id: id.into(),
        name: format!("room {id}"),
        task: String::new(),
        status: "idle".into(),
        badge: 0,
        harnesses: Vec::new(),
        active_harness_id: String::new(),
        cwd: None,
        branch: None,
        repo: None,
        archived: None,
        repo_root: None,
        attention: None,
        created_by: None,
        closed_by: None,
        todos: None,
        revision: 0,
        retired: None,
        repo_identity: None,
        gate: None,
    }
}

#[allow(dead_code)] // used by the db tests only, not by the `test-support` feature
pub(super) fn harness(id: &str) -> Harness {
    Harness {
        id: id.into(),
        kind: "claude".into(),
        name: id.into(),
        status: "running".into(),
        model: String::new(),
        tokens: "0".into(),
        live: None,
        cmd: None,
        cwd: None,
        session_id: None,
        agent: None,
        design_entry: None,
        design_device: None,
        pending_notifications: None,
        created_by: None,
        shell_claim: None,
        remote: None,
        env_profile: None,
        hermes_profile: None,
        opencode_version: None,
        launch: None,
        desired_run: None,
        restart_gen: None,
        front_end: None,
        last_size: None,
        session_options: std::collections::BTreeMap::new(),
    }
}

/// Give up on a queued outbox row as expiry does.
pub fn expire_outbox_row(db: &Database, id: &str) {
    db.conn
        .lock()
        .execute(
            "UPDATE mail_outbox SET state = 'expired' WHERE id = ?1",
            rusqlite::params![id],
        )
        .unwrap();
}

/// Set when the time of a queued outbox row is up.
pub fn set_outbox_expiry(db: &Database, id: &str, expires_ms: i64) {
    db.conn
        .lock()
        .execute(
            "UPDATE mail_outbox SET expires_ms = ?2 WHERE id = ?1",
            rusqlite::params![id, expires_ms],
        )
        .unwrap();
}

/// Put what a linked daemon sent here outside every receiving cap.
pub fn age_peer_messages(db: &Database, daemon_id: &str) {
    db.conn
        .lock()
        .execute(
            "UPDATE harness_messages SET created_ms = 0 WHERE from_daemon_id = ?1",
            rusqlite::params![daemon_id],
        )
        .unwrap();
}
