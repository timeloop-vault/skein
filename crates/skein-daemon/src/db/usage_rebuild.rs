//! The db layer for rebuilding Claude `api_usage` history from transcripts
//! (#343): the per-harness outcome, the "it ran" marker, and a read-only
//! reader for the pass. The pass itself lives elsewhere.

use std::collections::HashSet;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use super::Database;

/// How the rebuild went for one harness (#343).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageRebuildStatus {
    Rebuilt,
    PartlyMissing,
    TranscriptMissing,
    NoSessionId,
    Unreadable,
}

impl UsageRebuildStatus {
    /// The stored `snake_case` string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rebuilt => "rebuilt",
            Self::PartlyMissing => "partly_missing",
            Self::TranscriptMissing => "transcript_missing",
            Self::NoSessionId => "no_session_id",
            Self::Unreadable => "unreadable",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        [
            Self::Rebuilt,
            Self::PartlyMissing,
            Self::TranscriptMissing,
            Self::NoSessionId,
            Self::Unreadable,
        ]
        .into_iter()
        .find(|status| status.as_str() == s)
    }
}

/// One `usage_rebuild_harness` row (#343).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRebuildHarnessRow {
    pub harness_id: String,
    pub room_id: String,
    pub status: UsageRebuildStatus,
    pub missing_turns: u32,
    /// The harness's usage history is known to have gaps.
    pub incomplete: bool,
    pub checked_ms: i64,
}

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS usage_rebuild_harness (
            harness_id TEXT PRIMARY KEY,
            room_id TEXT NOT NULL,
            status TEXT NOT NULL,
            missing_turns INTEGER NOT NULL,
            incomplete INTEGER NOT NULL,
            checked_ms INTEGER NOT NULL
        )",
        [],
    )
    .map_err(|e| e.to_string())?;
    // `sweep_orphans` needs an index leading with `room_id` (#658).
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_usage_rebuild_harness_room \
         ON usage_rebuild_harness(room_id)",
        [],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS usage_rebuild_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            version INTEGER NOT NULL,
            completed_ms INTEGER NOT NULL
        )",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl Database {
    /// A read-only connection of its own, so the rebuild's reads (#343)
    /// never hold the daemon's one connection lock.
    pub fn usage_reader(&self) -> Result<UsageReader, String> {
        UsageReader::open(&self.path)
    }

    /// Insert or overwrite one harness's rebuild outcome (#343).
    pub fn save_usage_rebuild_harness(&self, row: &UsageRebuildHarnessRow) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO usage_rebuild_harness \
             (harness_id, room_id, status, missing_turns, incomplete, checked_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(harness_id) DO UPDATE SET \
               room_id = excluded.room_id, status = excluded.status, \
               missing_turns = excluded.missing_turns, \
               incomplete = excluded.incomplete, checked_ms = excluded.checked_ms",
            params![
                row.harness_id,
                row.room_id,
                row.status.as_str(),
                row.missing_turns,
                i64::from(row.incomplete),
                row.checked_ms,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Every harness's rebuild outcome, by harness id (#343).
    pub fn usage_rebuild_harnesses(&self) -> Result<Vec<UsageRebuildHarnessRow>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT harness_id, room_id, status, missing_turns, incomplete, checked_ms \
                 FROM usage_rebuild_harness ORDER BY harness_id",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |r| {
            let status: String = r.get(2)?;
            Ok(UsageRebuildHarnessRow {
                harness_id: r.get(0)?,
                room_id: r.get(1)?,
                status: UsageRebuildStatus::parse(&status).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(
                        2,
                        rusqlite::types::Type::Text,
                        format!("unknown usage rebuild status {status}").into(),
                    )
                })?,
                missing_turns: r.get(3)?,
                incomplete: r.get::<_, i64>(4)? != 0,
                checked_ms: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
    }

    /// How many harnesses have incomplete usage history (#343).
    pub fn usage_history_incomplete_count(&self) -> Result<usize, String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT COUNT(*) FROM usage_rebuild_harness WHERE incomplete = 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(|e| e.to_string())
        .and_then(|n| usize::try_from(n).map_err(|e| e.to_string()))
    }

    /// Whether the rebuild has completed at `version` or later (#343).
    pub fn usage_rebuild_done(&self, version: u32) -> Result<bool, String> {
        rebuild_done(&self.conn.lock(), version)
    }

    /// Record that the rebuild completed at `version` (#343).
    pub fn mark_usage_rebuild_done(&self, version: u32, now_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO usage_rebuild_state (id, version, completed_ms) VALUES (1, ?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET \
               version = excluded.version, completed_ms = excluded.completed_ms",
            params![version, now_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// [`Database::usage_rebuild_done`] on any connection.
pub(super) fn rebuild_done(conn: &Connection, version: u32) -> Result<bool, String> {
    let stored: Option<i64> = conn
        .query_row(
            "SELECT version FROM usage_rebuild_state WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(stored.is_some_and(|v| v >= i64::from(version)))
}

/// Read-only queries over the recorded history. The ones here (#343) seek an
/// index by `harness_id`; the telemetry roll-up (#344) is in `telemetry`.
pub struct UsageReader {
    pub(super) conn: Connection,
}

/// Loose index scan: one seek per distinct harness id, as in `sweep.rs`.
const FIRST_HARNESS_SQL: &str =
    "SELECT harness_id, room_id FROM harness_actions ORDER BY harness_id LIMIT 1";
const NEXT_HARNESS_SQL: &str = "SELECT harness_id, room_id FROM harness_actions \
     WHERE harness_id > ?1 ORDER BY harness_id LIMIT 1";
const TRANSCRIPT_SOURCES_SQL: &str = "SELECT source FROM harness_actions \
     WHERE harness_id = ?1 AND kind IN ('turn_cost', 'tool_call') AND source IS NOT NULL \
       AND (harness_kind = 'claude' OR harness_kind IS NULL)";
const FIRST_ACTION_SQL: &str = "SELECT timestamp_ms FROM harness_actions \
     WHERE harness_id = ?1 AND timestamp_ms > 0 AND kind <> 'api_usage' \
     ORDER BY timestamp_ms LIMIT 1";
const FIRST_EVENT_SQL: &str = "SELECT timestamp_ms FROM harness_events \
     WHERE harness_id = ?1 AND timestamp_ms > 0 ORDER BY timestamp_ms LIMIT 1";
const USAGE_SOURCES_SQL: &str = "SELECT source FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'api_usage' AND source IS NOT NULL";
const TURN_REQUESTS_SQL: &str = "SELECT json_extract(payload, '$.request_id') \
     FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'turn_cost' AND timestamp_ms >= ?2 \
       AND json_extract(payload, '$.request_id') IS NOT NULL";
const USAGE_REQUESTS_SQL: &str = "SELECT json_extract(payload, '$.request_id') \
     FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'api_usage' \
       AND json_extract(payload, '$.request_id') IS NOT NULL";
/// `json_type` is SQL NULL only for a missing key, so a JSON null counts.
const HAS_CLAUDE_WORK_SQL: &str = "SELECT EXISTS (SELECT 1 FROM harness_actions \
       WHERE harness_id = ?1 AND kind = 'turn_cost' \
         AND json_type(payload, '$.request_id') IS NOT NULL) \
     OR EXISTS (SELECT 1 FROM harness_actions \
       WHERE harness_id = ?1 AND kind = 'tool_call' AND harness_kind = 'claude')";

impl UsageReader {
    /// A read-only connection to the database at `path`.
    pub(super) fn open(path: &std::path::Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    /// Every harness id in `harness_actions`, with its room id.
    pub fn harness_ids(&self) -> Result<Vec<(String, String)>, String> {
        let pair = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        let mut next = self
            .conn
            .prepare(NEXT_HARNESS_SQL)
            .map_err(|e| e.to_string())?;
        let mut cur = self
            .conn
            .query_row(FIRST_HARNESS_SQL, [], pair)
            .optional()
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(found) = cur {
            cur = next
                .query_row([&found.0], pair)
                .optional()
                .map_err(|e| e.to_string())?;
            out.push(found);
        }
        Ok(out)
    }

    /// Transcript row uuids: the `source` of the `turn_cost` and
    /// `tool_call` rows Claude wrote (or a row from before #538).
    pub fn transcript_sources(&self, harness_id: &str) -> Result<Vec<String>, String> {
        self.strings(TRANSCRIPT_SOURCES_SQL, params![harness_id])
    }

    /// When Skein began recording the harness: the later of its first
    /// action (`api_usage` aside) and its first phase event. A resumed
    /// conversation is backfilled on first attach with its own old
    /// timestamps, so the first action alone can predate the harness,
    /// while events carry wall clock time.
    pub fn start_ms(&self, harness_id: &str) -> Result<Option<i64>, String> {
        let first = |sql: &str| {
            self.conn
                .query_row(sql, [harness_id], |r| r.get::<_, i64>(0))
                .optional()
                .map_err(|e| e.to_string())
        };
        // `None` sorts below any `Some`, so one missing side is ignored.
        Ok(first(FIRST_ACTION_SQL)?.max(first(FIRST_EVENT_SQL)?))
    }

    /// The `source` (`message.id`) of every `api_usage` row.
    pub fn usage_sources(&self, harness_id: &str) -> Result<HashSet<String>, String> {
        self.strings(USAGE_SOURCES_SQL, params![harness_id])
    }

    /// Request ids of the `turn_cost` rows at or after `since_ms`.
    pub fn turn_requests(&self, harness_id: &str, since_ms: i64) -> Result<Vec<String>, String> {
        self.strings(TURN_REQUESTS_SQL, params![harness_id, since_ms])
    }

    /// Request ids of the `api_usage` rows.
    pub fn usage_requests(&self, harness_id: &str) -> Result<HashSet<String>, String> {
        self.strings(USAGE_REQUESTS_SQL, params![harness_id])
    }

    /// Whether the harness did anything only Claude records: a `turn_cost`
    /// with a `request_id` key, or a Claude `tool_call`.
    pub fn has_claude_work(&self, harness_id: &str) -> Result<bool, String> {
        self.conn
            .query_row(HAS_CLAUDE_WORK_SQL, [harness_id], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    fn strings<C: FromIterator<String>>(
        &self,
        sql: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<C, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        stmt.query_map(args, |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<C, _>>()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
