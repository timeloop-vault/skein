//! Outbox mail that will not arrive (#1112): ending a queued row with its
//! notice, finding the rows to end, and purging finished ones. The db reads
//! no clock: callers pass the times.

use rusqlite::{Params, params};

use super::mail::insert_message;
use super::{Database, HarnessMessageRow};

/// The `notice` of a row that says a message was not delivered.
pub const UNDELIVERABLE_NOTICE: &str = "undeliverable";

/// How a queued row ends without being delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxEnd<'a> {
    /// `code` becomes the row's `last_error`.
    Failed { code: &'a str },
    /// `last_error` stays as the last attempt left it.
    Expired,
}

/// The harness that is told. `body` gets whether the message may have been
/// delivered anyway. It runs inside the transaction: it must not use the db.
#[derive(Clone, Copy)]
pub struct NoticeTo<'a> {
    pub room_id: &'a str,
    pub harness_id: &'a str,
    pub body: &'a dyn Fn(bool) -> String,
}

/// A queued row, as far as routing its notice needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedRoute {
    pub id: String,
    pub to_daemon_id: String,
    pub to_id: String,
    pub from_room_id: String,
    pub from_harness_id: Option<String>,
}

impl Database {
    /// End a queued row and write its notice, both or neither. `false` when
    /// the row was not queued, and then nothing changes. `answered` says an
    /// attempt begun on this row was just answered, so it no longer counts
    /// as unanswered.
    pub fn end_outbox_message(
        &self,
        id: &str,
        end: OutboxEnd<'_>,
        answered: bool,
        notice: Option<NoticeTo<'_>>,
        now_ms: i64,
    ) -> Result<bool, String> {
        let (state, code) = match end {
            OutboxEnd::Failed { code } => ("failed", Some(code)),
            OutboxEnd::Expired => ("expired", None),
        };
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let ended: Option<(i64, String)> = {
            let mut stmt = tx
                .prepare(
                    "UPDATE mail_outbox SET state = ?2, last_error = COALESCE(?3, last_error), \
                            unanswered = MAX(unanswered - ?4, 0) \
                     WHERE id = ?1 AND state = 'queued' \
                     RETURNING unanswered, from_room_id",
                )
                .map_err(|e| e.to_string())?;
            let mut rows = stmt
                .query(params![id, state, code, i64::from(answered)])
                .map_err(|e| e.to_string())?;
            rows.next()
                .map_err(|e| e.to_string())?
                .map(|row| Ok((row.get(0)?, row.get(1)?)))
                .transpose()
                .map_err(|e: rusqlite::Error| e.to_string())?
        };
        let Some((unanswered, from_room_id)) = ended else {
            return Ok(false);
        };
        if let Some(to) = notice {
            insert_message(
                &tx,
                &HarnessMessageRow {
                    id: uuid::Uuid::new_v4().to_string(),
                    room_id: to.room_id.to_owned(),
                    harness_id: to.harness_id.to_owned(),
                    from_room_id,
                    body: (to.body)(unanswered > 0),
                    created_ms: now_ms,
                    notice: Some(UNDELIVERABLE_NOTICE.to_owned()),
                    about_message_id: Some(id.to_owned()),
                    ..Default::default()
                },
            )?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// The queued rows whose time is up at `now_ms`, oldest first.
    pub fn expired_outbox_messages(&self, now_ms: i64) -> Result<Vec<QueuedRoute>, String> {
        self.queued_routes("expires_ms <= ?1", params![now_ms])
    }

    /// Every queued row for one daemon, oldest first.
    pub fn queued_outbox_messages_for(
        &self,
        to_daemon_id: &str,
    ) -> Result<Vec<QueuedRoute>, String> {
        self.queued_routes("to_daemon_id = ?1", params![to_daemon_id])
    }

    fn queued_routes(&self, filter: &str, args: impl Params) -> Result<Vec<QueuedRoute>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, to_daemon_id, to_id, from_room_id, from_harness_id \
                 FROM mail_outbox WHERE state = 'queued' AND {filter} ORDER BY seq"
            ))
            .map_err(|e| e.to_string())?;
        stmt.query_map(args, |row| {
            Ok(QueuedRoute {
                id: row.get(0)?,
                to_daemon_id: row.get(1)?,
                to_id: row.get(2)?,
                from_room_id: row.get(3)?,
                from_harness_id: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
    }

    /// Delete the finished rows created before `cutoff_ms`; returns how many.
    pub fn purge_finished_outbox_messages(&self, cutoff_ms: i64) -> Result<usize, String> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM mail_outbox WHERE state != 'queued' AND created_ms < ?1",
            params![cutoff_ms],
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
