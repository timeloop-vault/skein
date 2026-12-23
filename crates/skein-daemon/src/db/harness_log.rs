//! The `harness_events` and `harness_actions` append-only logs. Split out of db.rs (#454).

use rusqlite::params;

use super::Database;

mod model;

pub use skein_proto::harness_log::{HarnessAction, HarnessEvent};

/// The newest `turn_cost` row of one harness (see `latest_turn_costs`).
#[derive(Debug, Clone)]
pub struct LatestTurnCost {
    /// `harness_actions.id` of the row.
    pub row_id: i64,
    pub harness_id: String,
    pub payload: String,
    /// `None` for rows written before the column existed (#538).
    pub harness_kind: Option<String>,
    pub timestamp_ms: i64,
}

/// One row to insert via the batch path, `record_harness_actions`
/// (#171e). `harness_id`/`room_id` aren't here — a batch is always for
/// one harness in one room, so the caller passes those once for the
/// whole slice instead of repeating them per row. Adapters build these
/// from their own (per-module, identically shaped) `ExtractedAction`.
pub struct NewHarnessAction {
    pub timestamp_ms: i64,
    pub kind: &'static str,
    pub payload: String,
    pub source: Option<String>,
}

/// The v1 `kind` vocabulary for [`HarnessAction`] rows. Adapters and
/// consumers refer to these constants instead of magic strings so a
/// rename is one place. Adding a new kind doesn't require changing
/// this list — it's a convenience, not a constraint.
///
/// `#[allow(dead_code)]` because this PR lands the schema + record/
/// read API ahead of the adapter PRs that consume the full kind set.
#[allow(dead_code)]
pub mod action_kind {
    pub const TOOL_CALL: &str = "tool_call";
    pub const PLAN_CHANGE: &str = "plan_change";
    pub const PATCH: &str = "patch";
    pub const PR_LINK: &str = "pr_link";
    pub const QUEUE_OP: &str = "queue_op";
    pub const EDITED_TEXT_FILE: &str = "edited_text_file";
    pub const SLASH_COMMAND: &str = "slash_command";
    pub const AWAY_SUMMARY: &str = "away_summary";
    pub const TURN_DURATION: &str = "turn_duration";
    pub const API_ERROR: &str = "api_error";
    pub const TURN_COST: &str = "turn_cost";
    pub const COST_STATE: &str = "cost_state";
    pub const PERMISSION_MODE: &str = "permission_mode";
    pub const AI_TITLE: &str = "ai_title";
    pub const BRIDGE_STATUS: &str = "bridge_status";
    pub const USER_PROMPT: &str = "user_prompt";
    pub const COMPACTION: &str = "compaction";
    pub const REASONING: &str = "reasoning";
    /// A subagent transcript reached its terminal row (epic #298). The
    /// delegation itself already renders via the main transcript's
    /// `Agent` `tool_call` row; this is the other end, for background
    /// subagents where nothing else ever marks completion.
    pub const SUBAGENT_END: &str = "subagent_end";
    /// A #327 mailbox message landed for this harness (#329) — the
    /// recipient's side of a `send_message`. Paired with
    /// [`MESSAGE_OUT`] on the sender, same timestamp, same payload; no
    /// message body in either, so the feed shows who talked to whom
    /// without duplicating what `read_messages` already guards.
    pub const MESSAGE_IN: &str = "message_in";
    /// The sender's side of a #327 mailbox `send_message` (#329). See
    /// [`MESSAGE_IN`].
    pub const MESSAGE_OUT: &str = "message_out";
    /// One row per Claude API response (one `message.id`), from the main
    /// and the subagent transcripts alike; `source` is that `message.id`.
    /// Idempotent per (harness, `source`) through the unique index
    /// `idx_harness_actions_api_usage`, so a replay inserts nothing. This
    /// is the cost source (epic #257), unlike [`TURN_COST`], which is only
    /// the end-of-turn marker.
    pub const API_USAGE: &str = "api_usage";
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<HarnessEvent> {
    Ok(HarnessEvent {
        id: row.get(0)?,
        harness_id: row.get(1)?,
        room_id: row.get(2)?,
        from_phase: row.get(3)?,
        to_phase: row.get(4)?,
        timestamp_ms: row.get(5)?,
        has_user_input: row.get::<_, i64>(6)? != 0,
        source: row.get(7)?,
    })
}

fn row_to_action(row: &rusqlite::Row<'_>) -> rusqlite::Result<HarnessAction> {
    Ok(HarnessAction {
        id: row.get(0)?,
        harness_id: row.get(1)?,
        room_id: row.get(2)?,
        timestamp_ms: row.get(3)?,
        kind: row.get(4)?,
        payload: row.get(5)?,
        source: row.get(6)?,
        harness_kind: row.get(7)?,
    })
}

impl Database {
    /// Append one row to `harness_events`. The TS side calls this
    /// per real phase transition. We don't dedupe or validate phase
    /// strings here — the activity store is the source of truth and
    /// will only emit real transitions.
    #[allow(clippy::too_many_arguments)]
    pub fn record_harness_event(
        &self,
        harness_id: &str,
        room_id: &str,
        from_phase: &str,
        to_phase: &str,
        timestamp_ms: i64,
        has_user_input: bool,
        source: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO harness_events \
             (harness_id, room_id, from_phase, to_phase, timestamp_ms, has_user_input, source) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                harness_id,
                room_id,
                from_phase,
                to_phase,
                timestamp_ms,
                i64::from(has_user_input),
                source,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Most recent events for a single harness with `timestamp_ms > since_ms`.
    /// Ordered newest-first. `limit` caps the result; the caller picks a
    /// sensible bound (a hundred or two is plenty for a "what changed
    /// while I was away" surface).
    pub fn recent_harness_events_by_harness(
        &self,
        harness_id: &str,
        since_ms: i64,
        limit: i64,
    ) -> Result<Vec<HarnessEvent>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, harness_id, room_id, from_phase, to_phase, \
                        timestamp_ms, has_user_input, source \
                 FROM harness_events \
                 WHERE harness_id = ?1 AND timestamp_ms > ?2 \
                 ORDER BY timestamp_ms DESC, id DESC \
                 LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![harness_id, since_ms, limit], row_to_event)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Most recent events across every harness in a room. Same shape
    /// as the per-harness query but useful for the L7 activity feed
    /// once it lands.
    pub fn recent_harness_events_by_room(
        &self,
        room_id: &str,
        since_ms: i64,
        limit: i64,
    ) -> Result<Vec<HarnessEvent>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, harness_id, room_id, from_phase, to_phase, \
                        timestamp_ms, has_user_input, source \
                 FROM harness_events \
                 WHERE room_id = ?1 AND timestamp_ms > ?2 \
                 ORDER BY timestamp_ms DESC, id DESC \
                 LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![room_id, since_ms, limit], row_to_event)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Append one row to `harness_actions`. Adapters call this from
    /// the Rust side per extracted action; the canonical payload
    /// shape per `kind` is documented in the design brief. We don't
    /// validate `payload` here — it's stored verbatim.
    ///
    /// Returns `Some(id)` for a new row and `None` when the insert was
    /// ignored by a unique index (an `api_usage` row already recorded for
    /// this harness and `source`); callers must not broadcast a `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_harness_action(
        &self,
        harness_id: &str,
        room_id: &str,
        timestamp_ms: i64,
        kind: &str,
        payload: &str,
        source: Option<&str>,
        harness_kind: Option<&str>,
    ) -> Result<Option<i64>, String> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO harness_actions \
             (harness_id, room_id, timestamp_ms, kind, payload, source, harness_kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    harness_id,
                    room_id,
                    timestamp_ms,
                    kind,
                    payload,
                    source,
                    harness_kind
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok((changed > 0).then(|| conn.last_insert_rowid()))
    }

    /// The highest Hermes `state.db` `messages.id` already recorded for
    /// `harness_id` + `session_id` by `source` (#625): the tail's resume
    /// cursor. `turn_cost` rows carry no `message_id`, so they never count.
    pub fn max_recorded_message_id(
        &self,
        harness_id: &str,
        session_id: &str,
        source: &str,
    ) -> Result<Option<i64>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT MAX(json_extract(payload, '$.message_id')) FROM harness_actions \
             WHERE harness_id = ?1 AND source = ?2 AND kind <> 'turn_cost' \
               AND json_extract(payload, '$.session_id') = ?3",
            params![harness_id, source, session_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    /// Payload of the newest `turn_cost` row of `harness_id` + `session_id`
    /// by `source` (#625): carries the cumulative snapshot the next
    /// per-turn delta is measured against.
    pub fn last_turn_cost_payload(
        &self,
        harness_id: &str,
        session_id: &str,
        source: &str,
    ) -> Result<Option<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT payload FROM harness_actions \
                 WHERE harness_id = ?1 AND source = ?2 AND kind = 'turn_cost' \
                   AND json_extract(payload, '$.session_id') = ?3 \
                 ORDER BY id DESC LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![harness_id, source, session_id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        rows.next().transpose().map_err(|e| e.to_string())
    }

    /// Payloads of a harness's `turn_cost` rows without a `source`: the
    /// opencode v1 rows from before #1117, which backfill matches by content.
    pub fn unsourced_turn_cost_payloads(&self, harness_id: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT payload FROM harness_actions \
                 WHERE harness_id = ?1 AND kind = 'turn_cost' AND source IS NULL",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map(params![harness_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Newest `turn_cost` row of each given harness, as
    /// `(harness_id, payload, harness_kind, timestamp_ms)`. Newest by `id`,
    /// never by timestamp: old opencode rows may carry `timestamp_ms` 0. Harnesses
    /// with no such row are absent. One indexed lookup per id, via
    /// `idx_harness_actions_harness_kind(harness_id, kind, id)`.
    pub fn latest_turn_costs(&self, harness_ids: &[String]) -> Result<Vec<LatestTurnCost>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT payload, harness_kind, timestamp_ms, id FROM harness_actions \
                 WHERE harness_id = ?1 AND kind = 'turn_cost' \
                 ORDER BY id DESC LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for id in harness_ids {
            let mut rows = stmt
                .query_map(params![id], |r| {
                    Ok(LatestTurnCost {
                        harness_id: id.clone(),
                        payload: r.get(0)?,
                        harness_kind: r.get(1)?,
                        timestamp_ms: r.get(2)?,
                        row_id: r.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            if let Some(row) = rows.next().transpose().map_err(|e| e.to_string())? {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// Batch counterpart to `record_harness_action` (#171e). The two
    /// backfill scans (Claude JSONL history, opencode `SQLite`
    /// history) walk a whole session's worth of rows in one shot at
    /// attach time; inserting each one individually meant one lock +
    /// one implicit transaction per row. This takes the lock once,
    /// opens a single transaction, reuses one prepared statement for
    /// every row, and commits — `harness_id`/`room_id` are stamped on
    /// every row (as is `harness_kind`) exactly like the per-call path.
    /// Empty `rows` is a no-op (no lock taken). Returns the number of
    /// rows inserted (an `api_usage` row already recorded is ignored and
    /// not counted).
    pub fn record_harness_actions(
        &self,
        harness_id: &str,
        room_id: &str,
        harness_kind: Option<&str>,
        rows: &[NewHarnessAction],
    ) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut inserted = 0;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO harness_actions \
                     (harness_id, room_id, timestamp_ms, kind, payload, source, harness_kind) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|e| e.to_string())?;
            for row in rows {
                inserted += stmt
                    .execute(params![
                        harness_id,
                        room_id,
                        row.timestamp_ms,
                        row.kind,
                        row.payload,
                        row.source,
                        harness_kind
                    ])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(inserted)
    }

    /// Every non-null `source` already recorded for a harness. The opencode
    /// backfills (v2 #678, v1 cost rows #1117) dedupe by identity with it: the live and stored
    /// timestamps of one row differ, and the table has no uniqueness on
    /// `source`.
    pub fn harness_action_sources(
        &self,
        harness_id: &str,
    ) -> Result<std::collections::HashSet<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT source FROM harness_actions \
                 WHERE harness_id = ?1 AND source IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map(params![harness_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Largest `timestamp_ms` among a harness's rows whose `kind` is not
    /// `excluded_kind`; 0 when there are none. The transcript backfill
    /// watermark uses it to ignore `api_usage` rows, which can be written
    /// out of transcript order (a subagent response) and would otherwise
    /// push the watermark past unpersisted main-transcript rows.
    pub fn max_action_ts_excluding_kind(
        &self,
        harness_id: &str,
        excluded_kind: &str,
    ) -> Result<i64, String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT COALESCE(MAX(timestamp_ms), 0) FROM harness_actions              WHERE harness_id = ?1 AND kind != ?2",
            params![harness_id, excluded_kind],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    /// Most recent actions for a single harness with
    /// `timestamp_ms > since_ms`. Newest-first.
    pub fn recent_harness_actions_by_harness(
        &self,
        harness_id: &str,
        since_ms: i64,
        limit: i64,
    ) -> Result<Vec<HarnessAction>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, harness_id, room_id, timestamp_ms, kind, payload, source, harness_kind \
                 FROM harness_actions \
                 WHERE harness_id = ?1 AND timestamp_ms > ?2 \
                 ORDER BY timestamp_ms DESC, id DESC \
                 LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![harness_id, since_ms, limit], row_to_action)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Most recent actions across every harness in a room. Newest-first.
    /// Backs the Activity card's unified per-room timeline, so it leaves
    /// out `api_usage` (one row per API response, #341): they are cost
    /// data, not feed rows, and would crowd the newest-N backfill. Read
    /// them with `recent_harness_actions_by_room_and_kind`.
    pub fn recent_harness_actions_by_room(
        &self,
        room_id: &str,
        since_ms: i64,
        limit: i64,
    ) -> Result<Vec<HarnessAction>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, harness_id, room_id, timestamp_ms, kind, payload, source, harness_kind \
                 FROM harness_actions \
                 WHERE room_id = ?1 AND timestamp_ms > ?2 AND kind != 'api_usage' \
                 ORDER BY timestamp_ms DESC, id DESC \
                 LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![room_id, since_ms, limit], row_to_action)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Most recent actions of a single `kind` in a room. Backs the
    /// Plan card (`kind = "plan_change"`) and other per-kind surfaces.
    /// Uses the `(room_id, kind, timestamp_ms)` index.
    pub fn recent_harness_actions_by_room_and_kind(
        &self,
        room_id: &str,
        kind: &str,
        since_ms: i64,
        limit: i64,
    ) -> Result<Vec<HarnessAction>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, harness_id, room_id, timestamp_ms, kind, payload, source, harness_kind \
                 FROM harness_actions \
                 WHERE room_id = ?1 AND kind = ?2 AND timestamp_ms > ?3 \
                 ORDER BY timestamp_ms DESC, id DESC \
                 LIMIT ?4",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![room_id, kind, since_ms, limit], row_to_action)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
