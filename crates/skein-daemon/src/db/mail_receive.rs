//! Storing mail a linked daemon delivered into `harness_messages`. A resend
//! carries the same message id, so the id is what dedupes it. The db reads no
//! clock: callers pass `now_ms`.

use rusqlite::{Connection, OptionalExtension, params};

use super::Database;
use super::HarnessMessageRow;
use super::mail::{COLUMNS, row_to_message};

/// What [`Database::store_peer_message`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerMailInsert {
    Stored(HarnessMessageRow),
    /// The same daemon sent this id before; the row as it was stored then.
    AlreadyStored(HarnessMessageRow),
    /// The id belongs to another sender's message. Says nothing about it.
    Duplicate,
    InboxFull,
}

fn read_by_id(conn: &Connection, id: &str) -> Result<Option<HarnessMessageRow>, String> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM harness_messages WHERE id = ?1"),
        params![id],
        row_to_message,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn seen(stored: HarnessMessageRow, from_daemon_id: &str) -> PeerMailInsert {
    if stored.from_daemon_id.as_deref() == Some(from_daemon_id) {
        PeerMailInsert::AlreadyStored(stored)
    } else {
        PeerMailInsert::Duplicate
    }
}

impl Database {
    /// Store a peer's message in one transaction. A known id is answered
    /// before the unread cap, so a resend succeeds against a full inbox.
    /// `m.created_ms`, `read_ms`, `notice` and `about_message_id` are not
    /// taken from `m`: `created_ms` is `now_ms`, held at or above the newest
    /// from that daemon to that harness, so a clock step back cannot reorder
    /// its mail.
    pub fn store_peer_message(
        &self,
        m: &HarnessMessageRow,
        unread_cap: i64,
        now_ms: i64,
    ) -> Result<PeerMailInsert, String> {
        let Some(from_daemon_id) = m.from_daemon_id.as_deref() else {
            return Err("a peer's message needs from_daemon_id".into());
        };
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if let Some(stored) = read_by_id(&tx, &m.id)? {
            return Ok(seen(stored, from_daemon_id));
        }
        let unread: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM harness_messages \
                 WHERE room_id = ?1 AND harness_id = ?2 AND read_ms IS NULL",
                params![m.room_id, m.harness_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if unread >= unread_cap {
            return Ok(PeerMailInsert::InboxFull);
        }
        let newest: Option<i64> = tx
            .query_row(
                "SELECT MAX(created_ms) FROM harness_messages \
                 WHERE room_id = ?1 AND harness_id = ?2 AND from_daemon_id = ?3",
                params![m.room_id, m.harness_id, from_daemon_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        let created_ms = newest.map_or(now_ms, |n| n.max(now_ms));
        let inserted = tx
            .execute(
                "INSERT INTO harness_messages \
                 (id, room_id, harness_id, from_room_id, from_harness_id, body, created_ms, \
                  from_daemon_id, sent_ms, from_room_name, from_harness_name) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
                 ON CONFLICT DO NOTHING",
                params![
                    m.id,
                    m.room_id,
                    m.harness_id,
                    m.from_room_id,
                    m.from_harness_id,
                    m.body,
                    created_ms,
                    from_daemon_id,
                    m.sent_ms,
                    m.from_room_name,
                    m.from_harness_name,
                ],
            )
            .map_err(|e| e.to_string())?;
        let stored = read_by_id(&tx, &m.id)?.ok_or("the peer's message was not stored")?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(if inserted == 1 {
            PeerMailInsert::Stored(stored)
        } else {
            seen(stored, from_daemon_id)
        })
    }
}

#[cfg(test)]
mod tests;
