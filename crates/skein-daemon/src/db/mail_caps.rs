//! Storing a send under its caps (#1112): the counts and the insert are one
//! transaction, so concurrent sends cannot pass a cap. The db reads no clock
//! and knows no limits: callers pass both.

use rusqlite::{Connection, params};

use super::mail::insert_message;
use super::{Database, HarnessMessageRow, NewOutboxMessage};

/// How many messages one room may send, to this daemon and to linked ones
/// together, in a window that ends now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendRate {
    pub limit: i64,
    pub window_ms: i64,
}

/// The caps on queueing mail for a linked daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutboxCaps {
    pub rate: SendRate,
    pub queued_per_daemon: i64,
    pub queued_per_room: i64,
}

/// What [`Database::insert_outbox_message_capped`] did. A refusal carries the
/// count that reached its cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxInsert {
    Queued,
    RateLimited(i64),
    DaemonQueueFull(i64),
    RoomQueueFull(i64),
}

/// What [`Database::insert_local_message_capped`] did, as [`OutboxInsert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalInsert {
    Stored,
    RateLimited(i64),
    InboxFull(i64),
}

fn count(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<i64, String> {
    conn.query_row(sql, args, |row| row.get(0))
        .map_err(|e| e.to_string())
}

/// What the local room sent at or after `since_ms`; notices are not sends.
fn sent_since(conn: &Connection, from_room_id: &str, since_ms: i64) -> Result<i64, String> {
    count(
        conn,
        "SELECT (SELECT COUNT(*) FROM harness_messages \
                 WHERE from_daemon_id IS NULL AND notice IS NULL \
                   AND from_room_id = ?1 AND created_ms >= ?2) \
              + (SELECT COUNT(*) FROM mail_outbox \
                 WHERE from_room_id = ?1 AND created_ms >= ?2)",
        params![from_room_id, since_ms],
    )
}

impl Database {
    /// Queue `m` unless a cap is reached. `m.created_ms` and `m.expires_ms`
    /// are not taken from `m`: they are `now_ms` and `now_ms + lifetime_ms`.
    pub fn insert_outbox_message_capped(
        &self,
        m: &NewOutboxMessage,
        caps: &OutboxCaps,
        now_ms: i64,
        lifetime_ms: i64,
    ) -> Result<OutboxInsert, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let sent = sent_since(&tx, &m.from_room_id, now_ms - caps.rate.window_ms)?;
        if sent >= caps.rate.limit {
            return Ok(OutboxInsert::RateLimited(sent));
        }
        let for_daemon = count(
            &tx,
            "SELECT COUNT(*) FROM mail_outbox WHERE state = 'queued' AND to_daemon_id = ?1",
            params![m.to_daemon_id],
        )?;
        if for_daemon >= caps.queued_per_daemon {
            return Ok(OutboxInsert::DaemonQueueFull(for_daemon));
        }
        let for_room = count(
            &tx,
            "SELECT COUNT(*) FROM mail_outbox WHERE state = 'queued' AND from_room_id = ?1",
            params![m.from_room_id],
        )?;
        if for_room >= caps.queued_per_room {
            return Ok(OutboxInsert::RoomQueueFull(for_room));
        }
        tx.execute(
            "INSERT INTO mail_outbox \
             (id, to_daemon_id, to_id, from_room_id, from_harness_id, from_room_name, \
              from_harness_name, body, created_ms, expires_ms, state, attempts, unanswered) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'queued', 0, 0)",
            params![
                m.id,
                m.to_daemon_id,
                m.to_id,
                m.from_room_id,
                m.from_harness_id,
                m.from_room_name,
                m.from_harness_name,
                m.body,
                now_ms,
                now_ms.saturating_add(lifetime_ms),
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(OutboxInsert::Queued)
    }

    /// Store a local send unless the sending room's rate or the recipient's
    /// unread cap is reached, checked in that order. `m.created_ms` is now.
    pub fn insert_local_message_capped(
        &self,
        m: &HarnessMessageRow,
        rate: SendRate,
        unread_cap: i64,
    ) -> Result<LocalInsert, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let sent = sent_since(&tx, &m.from_room_id, m.created_ms - rate.window_ms)?;
        if sent >= rate.limit {
            return Ok(LocalInsert::RateLimited(sent));
        }
        let unread = count(
            &tx,
            "SELECT COUNT(*) FROM harness_messages \
             WHERE room_id = ?1 AND harness_id = ?2 AND read_ms IS NULL AND notice IS NULL",
            params![m.room_id, m.harness_id],
        )?;
        if unread >= unread_cap {
            return Ok(LocalInsert::InboxFull(unread));
        }
        insert_message(&tx, m)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(LocalInsert::Stored)
    }
}

#[cfg(test)]
mod tests;
