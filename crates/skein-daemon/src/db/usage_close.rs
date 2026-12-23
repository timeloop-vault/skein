//! The to-dos left by a detached Claude transcript (#1116): a session whose
//! last response may still lack its `api_usage` row. A to-do is stored at
//! detach, so it survives a daemon stop or a later crash. A crash while
//! attached stores none; the next attach to that session covers it.

use rusqlite::{Connection, params};

use super::Database;

/// One `usage_close_pending` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageClosePending {
    pub harness_id: String,
    pub room_id: String,
    /// The session's main transcript.
    pub path: String,
    /// When the adapter was detached; later responses are someone else's.
    pub detached_ms: i64,
}

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS usage_close_pending (
            harness_id TEXT NOT NULL,
            room_id TEXT NOT NULL,
            path TEXT NOT NULL,
            detached_ms INTEGER NOT NULL,
            PRIMARY KEY (harness_id, path)
        )",
        [],
    )
    .map_err(|e| e.to_string())?;
    // `sweep_orphans` needs an index leading with `room_id` (#658).
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_usage_close_pending_room \
         ON usage_close_pending(room_id)",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl Database {
    /// Insert a to-do, replacing an older one for the same harness and path.
    pub fn save_usage_close_pending(&self, row: &UsageClosePending) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO usage_close_pending \
             (harness_id, room_id, path, detached_ms) VALUES (?1, ?2, ?3, ?4)",
            params![row.harness_id, row.room_id, row.path, row.detached_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Every stored to-do.
    pub fn usage_close_pending(&self) -> Result<Vec<UsageClosePending>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT harness_id, room_id, path, detached_ms FROM usage_close_pending \
                 ORDER BY detached_ms, harness_id, path",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(UsageClosePending {
                    harness_id: r.get(0)?,
                    room_id: r.get(1)?,
                    path: r.get(2)?,
                    detached_ms: r.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    /// Drop the to-do for a harness and path, if any.
    pub fn delete_usage_close_pending(&self, harness_id: &str, path: &str) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM usage_close_pending WHERE harness_id = ?1 AND path = ?2",
            params![harness_id, path],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Drop a handled to-do, unless a later detach has replaced it.
    pub fn finish_usage_close_pending(&self, row: &UsageClosePending) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM usage_close_pending \
             WHERE harness_id = ?1 AND path = ?2 AND detached_ms = ?3",
            params![row.harness_id, row.path, row.detached_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
