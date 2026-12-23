//! The db layer of the one-time repair of opencode v1 cost rows (#1117): the
//! rows without a `source`, the update that links them to their store part and fills their origin,
//! and the "it ran" marker.

use rusqlite::{Connection, OptionalExtension, params};

use super::{Database, UsageReader};

/// A `turn_cost` row without a `source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpencodeCostRow {
    pub id: i64,
    pub timestamp_ms: i64,
    pub payload: String,
}

/// What the repair writes to one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpencodeCostLink {
    pub id: i64,
    /// The store's part id.
    pub source: String,
    /// The part's creation time; only an undated row takes it.
    pub time_created: i64,
    /// The step's origin; each fills its payload key only where the row has
    /// none (missing or null).
    pub model: Option<String>,
    pub provider: Option<String>,
    pub session_id: Option<String>,
}

/// Seeks `idx_harness_actions_harness_kind(harness_id, kind, id)`. A NULL
/// `harness_kind` is a row from before #538.
const UNSOURCED_SQL: &str = "SELECT id, timestamp_ms, payload FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'turn_cost' AND source IS NULL \
       AND (harness_kind = 'opencode' OR harness_kind IS NULL)";
const SOURCES_SQL: &str = "SELECT source FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'turn_cost' AND source IS NOT NULL";
/// Re-checks `source IS NULL`, so a second writer changes nothing. `SQLite`'s
/// JSON functions keep the number text and key order of the stored payload.
/// `json_insert` adds the missing keys; `json_replace` fills the null ones
/// (`$._` is in no payload, so it replaces nothing).
const LINK_SQL: &str = "UPDATE harness_actions SET source = ?1, \
       timestamp_ms = CASE WHEN timestamp_ms = 0 THEN ?2 ELSE timestamp_ms END, \
       payload = json_replace( \
         json_insert(payload, '$.model', ?4, '$.provider', ?5, '$.session_id', ?6), \
         iif(json_type(payload, '$.model') = 'null', '$.model', '$._'), ?4, \
         iif(json_type(payload, '$.provider') = 'null', '$.provider', '$._'), ?5, \
         iif(json_type(payload, '$.session_id') = 'null', '$.session_id', '$._'), ?6) \
     WHERE id = ?3 AND kind = 'turn_cost' AND source IS NULL";

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS opencode_cost_repair_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            version INTEGER NOT NULL,
            completed_ms INTEGER NOT NULL
        )",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl UsageReader {
    /// One harness's `turn_cost` rows without a `source` that opencode, or an
    /// unnamed harness kind, wrote.
    pub fn unsourced_cost_rows(&self, harness_id: &str) -> Result<Vec<OpencodeCostRow>, String> {
        let mut stmt = self
            .conn
            .prepare_cached(UNSOURCED_SQL)
            .map_err(|e| e.to_string())?;
        stmt.query_map([harness_id], |r| {
            Ok(OpencodeCostRow {
                id: r.get(0)?,
                timestamp_ms: r.get(1)?,
                payload: r.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
    }

    /// The `source` of every `turn_cost` row of one harness that has one.
    pub fn cost_sources(&self, harness_id: &str) -> Result<Vec<String>, String> {
        let mut stmt = self
            .conn
            .prepare_cached(SOURCES_SQL)
            .map_err(|e| e.to_string())?;
        stmt.query_map([harness_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }
}

impl Database {
    /// Link a batch of rows in one transaction. Returns those that changed.
    pub fn link_opencode_cost_rows<'a>(
        &self,
        links: &'a [OpencodeCostLink],
    ) -> Result<Vec<&'a OpencodeCostLink>, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut changed = Vec::new();
        {
            let mut stmt = tx.prepare(LINK_SQL).map_err(|e| e.to_string())?;
            for link in links {
                let n = stmt
                    .execute(params![
                        link.source,
                        link.time_created,
                        link.id,
                        link.model,
                        link.provider,
                        link.session_id
                    ])
                    .map_err(|e| e.to_string())?;
                if n > 0 {
                    changed.push(link);
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(changed)
    }

    /// Whether the cost repair has completed at `version` or later.
    pub fn opencode_cost_repair_done(&self, version: u32) -> Result<bool, String> {
        let conn = self.conn.lock();
        let stored: Option<i64> = conn
            .query_row(
                "SELECT version FROM opencode_cost_repair_state WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(stored.is_some_and(|v| v >= i64::from(version)))
    }

    /// Record that the cost repair completed at `version`.
    pub fn mark_opencode_cost_repair_done(&self, version: u32, now_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO opencode_cost_repair_state (id, version, completed_ms) \
             VALUES (1, ?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET \
               version = excluded.version, completed_ms = excluded.completed_ms",
            params![version, now_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
