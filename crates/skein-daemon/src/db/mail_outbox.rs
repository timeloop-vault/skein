//! Mail waiting to be delivered to a linked daemon (`mail_outbox`). `seq` is
//! the send order, not a clock. `unanswered` counts attempts that may have
//! reached the peer and got no answer: it is raised before sending, so a
//! crash mid-attempt still leaves a trace. A row only ever leaves `queued`.
//! The db reads no clock: callers pass the times. The table has no
//! `room_id`: the orphan sweep leaves it alone.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, params};

use super::Database;

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS mail_outbox (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            to_daemon_id TEXT NOT NULL,
            to_id TEXT NOT NULL,
            from_room_id TEXT NOT NULL,
            from_harness_id TEXT,
            from_room_name TEXT,
            from_harness_name TEXT,
            body TEXT NOT NULL,
            created_ms INTEGER NOT NULL,
            expires_ms INTEGER NOT NULL,
            state TEXT NOT NULL,
            attempts INTEGER NOT NULL,
            unanswered INTEGER NOT NULL,
            last_error TEXT,
            delivered_ms INTEGER,
            to_room_id TEXT,
            to_harness_id TEXT,
            to_room_name TEXT,
            to_harness_name TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_mail_outbox_queued
            ON mail_outbox(to_daemon_id, to_id, seq) WHERE state = 'queued';
        CREATE INDEX IF NOT EXISTS idx_mail_outbox_sender
            ON mail_outbox(from_room_id, created_ms);",
    )
    .map_err(|e| e.to_string())
}

/// Where an outbox row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxState {
    Queued,
    Delivered,
    Failed,
    Expired,
}

impl OutboxState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Delivered => "delivered",
            Self::Failed => "failed",
            Self::Expired => "expired",
        }
    }
}

impl FromSql for OutboxState {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "queued" => Ok(Self::Queued),
            "delivered" => Ok(Self::Delivered),
            "failed" => Ok(Self::Failed),
            "expired" => Ok(Self::Expired),
            other => Err(FromSqlError::Other(
                format!("unknown outbox state {other:?}").into(),
            )),
        }
    }
}

/// What the sender knows when it queues a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewOutboxMessage {
    pub id: String,
    pub to_daemon_id: String,
    /// The recipient as given, without the daemon.
    pub to_id: String,
    pub from_room_id: String,
    pub from_harness_id: Option<String>,
    pub from_room_name: Option<String>,
    pub from_harness_name: Option<String>,
    pub body: String,
    pub created_ms: i64,
    pub expires_ms: i64,
}

/// The harness the peer resolved `to_id` to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutboxRecipient {
    pub room_id: Option<String>,
    pub harness_id: Option<String>,
    pub room_name: Option<String>,
    pub harness_name: Option<String>,
}

/// One row of `mail_outbox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailOutboxRow {
    pub seq: i64,
    pub message: NewOutboxMessage,
    pub state: OutboxState,
    pub attempts: i64,
    pub unanswered: i64,
    pub last_error: Option<String>,
    pub delivered_ms: Option<i64>,
    /// All `None` until delivered.
    pub recipient: OutboxRecipient,
}

pub(super) const COLUMNS: &str = "seq, id, to_daemon_id, to_id, from_room_id, from_harness_id, \
     from_room_name, from_harness_name, body, created_ms, expires_ms, state, attempts, \
     unanswered, last_error, delivered_ms, to_room_id, to_harness_id, to_room_name, \
     to_harness_name";

pub(super) fn row_to_outbox(row: &rusqlite::Row<'_>) -> rusqlite::Result<MailOutboxRow> {
    Ok(MailOutboxRow {
        seq: row.get(0)?,
        message: NewOutboxMessage {
            id: row.get(1)?,
            to_daemon_id: row.get(2)?,
            to_id: row.get(3)?,
            from_room_id: row.get(4)?,
            from_harness_id: row.get(5)?,
            from_room_name: row.get(6)?,
            from_harness_name: row.get(7)?,
            body: row.get(8)?,
            created_ms: row.get(9)?,
            expires_ms: row.get(10)?,
        },
        state: row.get(11)?,
        attempts: row.get(12)?,
        unanswered: row.get(13)?,
        last_error: row.get(14)?,
        delivered_ms: row.get(15)?,
        recipient: OutboxRecipient {
            room_id: row.get(16)?,
            harness_id: row.get(17)?,
            room_name: row.get(18)?,
            harness_name: row.get(19)?,
        },
    })
}

impl Database {
    pub fn insert_outbox_message(&self, m: &NewOutboxMessage) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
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
                m.created_ms,
                m.expires_ms,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn outbox_message(&self, id: &str) -> Result<Option<MailOutboxRow>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM mail_outbox WHERE id = ?1"),
            params![id],
            row_to_outbox,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// The daemons that have queued mail.
    pub fn outbox_queued_daemons(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT to_daemon_id FROM mail_outbox \
                 WHERE state = 'queued' ORDER BY to_daemon_id",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// The recipients (`to_id`) with queued mail on one daemon.
    pub fn outbox_queued_recipients(&self, to_daemon_id: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT to_id FROM mail_outbox \
                 WHERE state = 'queued' AND to_daemon_id = ?1 ORDER BY to_id",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map(params![to_daemon_id], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// The message next in line for a recipient.
    pub fn oldest_queued_outbox_message(
        &self,
        to_daemon_id: &str,
        to_id: &str,
    ) -> Result<Option<MailOutboxRow>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!(
                "SELECT {COLUMNS} FROM mail_outbox \
                 WHERE state = 'queued' AND to_daemon_id = ?1 AND to_id = ?2 \
                 ORDER BY seq LIMIT 1"
            ),
            params![to_daemon_id, to_id],
            row_to_outbox,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// Run before sending: `attempts` and `unanswered` go up by one. `false`
    /// when the row is not queued, and then nothing must be sent.
    pub fn begin_outbox_attempt(&self, id: &str) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET attempts = attempts + 1, unanswered = unanswered + 1 \
             WHERE id = ?1 AND state = 'queued'",
            params![id],
        )
    }

    /// The begun attempt was answered, or provably never sent, and the
    /// message stays queued.
    pub fn outbox_attempt_settled(&self, id: &str, error: &str) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET unanswered = MAX(unanswered - 1, 0), last_error = ?2 \
             WHERE id = ?1 AND state = 'queued'",
            params![id, error],
        )
    }

    /// The begun attempt was given up before anything was sent: `last_error`
    /// stays.
    pub fn outbox_attempt_unsent(&self, id: &str) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET unanswered = MAX(unanswered - 1, 0) \
             WHERE id = ?1 AND state = 'queued'",
            params![id],
        )
    }

    /// The begun attempt got no answer: `unanswered` stays raised.
    pub fn outbox_attempt_unanswered(&self, id: &str, error: &str) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET last_error = ?2 WHERE id = ?1 AND state = 'queued'",
            params![id, error],
        )
    }

    /// The peer answered the begun attempt: it has the message.
    pub fn mark_outbox_delivered(
        &self,
        id: &str,
        delivered_ms: i64,
        to: &OutboxRecipient,
    ) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET state = 'delivered', \
                    unanswered = MAX(unanswered - 1, 0), delivered_ms = ?2, \
                    to_room_id = ?3, to_harness_id = ?4, to_room_name = ?5, \
                    to_harness_name = ?6 \
             WHERE id = ?1 AND state = 'queued'",
            params![
                id,
                delivered_ms,
                to.room_id,
                to.harness_id,
                to.room_name,
                to.harness_name,
            ],
        )
    }

    /// The peer refused the begun attempt for good.
    pub fn mark_outbox_failed(&self, id: &str, error: &str) -> Result<bool, String> {
        self.update_queued(
            "UPDATE mail_outbox SET state = 'failed', \
                    unanswered = MAX(unanswered - 1, 0), last_error = ?2 \
             WHERE id = ?1 AND state = 'queued'",
            params![id, error],
        )
    }

    fn update_queued(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<bool, String> {
        let conn = self.conn.lock();
        conn.execute(sql, args)
            .map(|changed| changed > 0)
            .map_err(|e| e.to_string())
    }

    /// How many messages a local room queued since `since_ms`, in any state
    /// (for the send rate cap).
    pub fn outbox_messages_sent_since(
        &self,
        from_room_id: &str,
        since_ms: i64,
    ) -> Result<i64, String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT COUNT(*) FROM mail_outbox WHERE from_room_id = ?1 AND created_ms >= ?2",
            params![from_room_id, since_ms],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
