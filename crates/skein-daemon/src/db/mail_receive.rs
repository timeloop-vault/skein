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
    RateLimited,
}

/// What one linked daemon may have stored here.
#[derive(Debug, Clone, Copy)]
pub struct PeerMailCaps {
    /// Unread messages of the receiving harness, whoever sent them.
    pub unread: i64,
    /// Messages of this daemon in the last 60 s.
    pub per_minute: i64,
    /// Bytes of this daemon's bodies in the last 24 h.
    pub bytes_per_day: i64,
}

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;

const RECENT_COUNT_SQL: &str = "SELECT COUNT(*) FROM harness_messages \
     WHERE from_daemon_id = ?1 AND created_ms > ?2";
const RECENT_BYTES_SQL: &str = "SELECT COALESCE(SUM(octet_length(body)), 0) \
     FROM harness_messages WHERE from_daemon_id = ?1 AND created_ms > ?2";

fn over_peer_caps(
    conn: &Connection,
    from_daemon_id: &str,
    body: &str,
    caps: PeerMailCaps,
    now_ms: i64,
) -> Result<bool, String> {
    let since = |sql: &str, window_ms: i64| -> Result<i64, String> {
        conn.query_row(
            sql,
            params![from_daemon_id, now_ms.saturating_sub(window_ms)],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())
    };
    if since(RECENT_COUNT_SQL, MINUTE_MS)? >= caps.per_minute {
        return Ok(true);
    }
    let bytes = i64::try_from(body.len()).unwrap_or(i64::MAX);
    Ok(since(RECENT_BYTES_SQL, DAY_MS)?.saturating_add(bytes) > caps.bytes_per_day)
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
    /// before any cap, so a resend succeeds against a full inbox.
    /// `m.created_ms`, `read_ms`, `notice` and `about_message_id` are not
    /// taken from `m`: `created_ms` is `now_ms`, or one past the newest from
    /// that daemon to that harness when that is not earlier. Its arrival times
    /// strictly increase, so a clock step back cannot reorder its mail or make
    /// `since` paging skip one.
    pub fn store_peer_message(
        &self,
        m: &HarnessMessageRow,
        caps: PeerMailCaps,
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
                 WHERE room_id = ?1 AND harness_id = ?2 AND read_ms IS NULL AND notice IS NULL",
                params![m.room_id, m.harness_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if unread >= caps.unread {
            return Ok(PeerMailInsert::InboxFull);
        }
        if over_peer_caps(&tx, from_daemon_id, &m.body, caps, now_ms)? {
            return Ok(PeerMailInsert::RateLimited);
        }
        let newest: Option<i64> = tx
            .query_row(
                "SELECT MAX(created_ms) FROM harness_messages \
                 WHERE room_id = ?1 AND harness_id = ?2 AND from_daemon_id = ?3",
                params![m.room_id, m.harness_id, from_daemon_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        let created_ms = newest.map_or(now_ms, |n| now_ms.max(n.saturating_add(1)));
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
