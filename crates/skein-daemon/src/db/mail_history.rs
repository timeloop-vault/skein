//! `message_history`'s (#364) rows, over the mailbox and `mail_outbox` as one
//! list ordered by `(created_ms, id)`.

use rusqlite::{Connection, named_params};

use super::Database;
use super::mail::{COLUMNS, HarnessMessageRow, row_to_message};
use super::mail_outbox::{COLUMNS as OUTBOX_COLUMNS, MailOutboxRow, row_to_outbox};

#[cfg(test)]
mod tests;

/// One entry of the merged history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryRow {
    /// A mailbox row of this daemon, in either direction.
    Local(HarnessMessageRow),
    /// Mail sent to a linked daemon: always outbound.
    Sent(MailOutboxRow),
}

impl HistoryRow {
    fn key(&self) -> (i64, &str) {
        match self {
            Self::Local(m) => (m.created_ms, &m.id),
            Self::Sent(row) => (row.message.created_ms, &row.message.id),
        }
    }
}

/// Which history rows are wanted.
#[derive(Debug, Clone, Copy, Default)]
pub struct HistoryQuery<'a> {
    pub room_id: &'a str,
    pub harness_id: Option<&'a str>,
    pub inbound: bool,
    pub outbound: bool,
    /// A bare id on the daemon `with_daemon` (`None` = this one).
    pub with: Option<&'a str>,
    pub with_daemon: Option<&'a str>,
    /// Only rows after this time; with `after_id`, after that row's place in
    /// the order.
    pub after_ms: Option<i64>,
    pub after_id: Option<&'a str>,
    pub limit: u32,
}

/// The paging condition, the same for both tables.
const AFTER: &str = "(:after_ms IS NULL OR created_ms > :after_ms \
     OR (created_ms = :after_ms AND id > :after_id))";

impl Database {
    /// Bounded, filtered by counterpart, in one or both directions, oldest
    /// first, never touching `read_ms`. The caller checks that `after_id` is
    /// visible to it.
    pub fn harness_message_history(
        &self,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<HistoryRow>, String> {
        let conn = self.conn.lock();
        let mut rows = mailbox_rows(&conn, query)?;
        rows.extend(outbox_rows(&conn, query)?);
        rows.sort_by(|a, b| a.key().cmp(&b.key()));
        rows.truncate(query.limit as usize);
        Ok(rows)
    }
}

/// Inbound is the caller harness's own inbox — the same `room_id`/`harness_id`
/// scope `unread_harness_messages`/`all_harness_messages` read. Outbound is the
/// caller ROOM's sent mail (`from_room_id`), deliberately not narrowed to the
/// caller's own harness: any harness in the room counts. A delivery notice is
/// never outbound, and has no counterpart for `with` to match.
///
/// A sibling harness's message *to* the caller matches both branches: the
/// `NOT (room_id = :room AND harness_id = :harness)` on the outbound branch is
/// what keeps it inbound instead of returned twice. The `:harness IS NOT NULL`
/// guards exist because SQL's `NOT NULL` is `NULL`, not `TRUE`: with no caller
/// harness (a headless `direction: "out"` caller), `harness_id = :harness` alone
/// would make the outbound branch's `NOT (...)` evaluate to `NULL` and silently
/// drop every row.
fn mailbox_rows(conn: &Connection, q: &HistoryQuery<'_>) -> Result<Vec<HistoryRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} \
             FROM harness_messages \
             WHERE ( \
                 (:inbound AND :harness IS NOT NULL \
                  AND room_id = :room AND harness_id = :harness) \
                 OR (:outbound AND from_daemon_id IS NULL AND from_room_id = :room \
                     AND notice IS NULL \
                     AND NOT (:harness IS NOT NULL \
                              AND room_id = :room AND harness_id = :harness)) \
             ) \
             AND (:with IS NULL OR (notice IS NULL AND ( \
                 (:harness IS NOT NULL AND room_id = :room AND harness_id = :harness \
                  AND from_daemon_id IS :with_daemon \
                  AND (from_room_id = :with OR from_harness_id = :with)) \
                 OR (:with_daemon IS NULL AND from_daemon_id IS NULL \
                     AND from_room_id = :room \
                     AND NOT (:harness IS NOT NULL \
                              AND room_id = :room AND harness_id = :harness) \
                     AND (room_id = :with OR harness_id = :with)) \
             ))) \
             AND {AFTER} \
             ORDER BY created_ms, id \
             LIMIT :limit"
        ))
        .map_err(|e| e.to_string())?;
    stmt.query_map(
        named_params! {
            ":inbound": q.inbound,
            ":outbound": q.outbound,
            ":room": q.room_id,
            ":harness": q.harness_id,
            ":with": q.with,
            ":with_daemon": q.with_daemon,
            ":after_ms": q.after_ms,
            ":after_id": q.after_id,
            ":limit": q.limit,
        },
        |row| row_to_message(row).map(HistoryRow::Local),
    )
    .map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())
}

/// What the caller's room sent to linked daemons. Only a `with` qualified with
/// the row's daemon can match one.
fn outbox_rows(conn: &Connection, q: &HistoryQuery<'_>) -> Result<Vec<HistoryRow>, String> {
    if !q.outbound {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {OUTBOX_COLUMNS} \
             FROM mail_outbox \
             WHERE from_room_id = :room \
             AND (:with IS NULL OR (to_daemon_id = :with_daemon \
                  AND (to_id = :with OR to_room_id = :with OR to_harness_id = :with))) \
             AND {AFTER} \
             ORDER BY created_ms, id \
             LIMIT :limit"
        ))
        .map_err(|e| e.to_string())?;
    stmt.query_map(
        named_params! {
            ":room": q.room_id,
            ":with": q.with,
            ":with_daemon": q.with_daemon,
            ":after_ms": q.after_ms,
            ":after_id": q.after_id,
            ":limit": q.limit,
        },
        |row| row_to_outbox(row).map(HistoryRow::Sent),
    )
    .map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())
}
