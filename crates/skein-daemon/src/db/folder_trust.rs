//! The folders the user told Skein to trust for structured Claude sessions
//! (#1120).

use rusqlite::{Connection, params};

use super::Database;

/// One `folder_trust` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTrustRow {
    /// The normalised comparison key the caller computes.
    pub folder_key: String,
    /// The path to display.
    pub folder: String,
    pub trusted_at_ms: i64,
    /// `local` or `remote`: which kind of client answered.
    pub origin: String,
}

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS folder_trust (
            folder_key TEXT PRIMARY KEY,
            folder TEXT NOT NULL,
            trusted_at_ms INTEGER NOT NULL,
            origin TEXT NOT NULL
        )",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl Database {
    /// Store a trusted folder. A key already stored keeps its row: the
    /// first answer wins.
    pub fn folder_trust_insert(&self, row: &FolderTrustRow) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR IGNORE INTO folder_trust \
             (folder_key, folder, trusted_at_ms, origin) VALUES (?1, ?2, ?3, ?4)",
            params![row.folder_key, row.folder, row.trusted_at_ms, row.origin],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Whether any of `keys` is a stored `folder_key` (exact match).
    pub fn folder_trust_any(&self, keys: &[String]) -> Result<bool, String> {
        if keys.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare("SELECT EXISTS (SELECT 1 FROM folder_trust WHERE folder_key = ?1)")
            .map_err(|e| e.to_string())?;
        for key in keys {
            let found: bool = stmt
                .query_row(params![key], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Forget the folder stored under `folder_key` (exact match). Whether a
    /// row went.
    pub fn folder_trust_delete(&self, folder_key: &str) -> Result<bool, String> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM folder_trust WHERE folder_key = ?1",
            params![folder_key],
        )
        .map(|n| n > 0)
        .map_err(|e| e.to_string())
    }

    /// Every trusted folder, oldest first.
    pub fn folder_trust_list(&self) -> Result<Vec<FolderTrustRow>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT folder_key, folder, trusted_at_ms, origin FROM folder_trust \
                 ORDER BY trusted_at_ms, folder_key",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FolderTrustRow {
                    folder_key: r.get(0)?,
                    folder: r.get(1)?,
                    trusted_at_ms: r.get(2)?,
                    origin: r.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
