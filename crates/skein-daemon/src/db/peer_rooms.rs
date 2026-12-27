//! The last room list of each linked daemon (`peer_rooms`, #1113): a cache,
//! written only by `peer_rooms/refresh.rs`. No `room_id` column: the ids are
//! another daemon's, so the orphan sweep leaves it alone.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use skein_proto::peer::{PeerAttribution, PeerRoomSummary};

use super::Database;

#[cfg(test)]
mod tests;

pub(super) fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS peer_rooms (
            daemon_id TEXT PRIMARY KEY,
            rooms TEXT NOT NULL,
            has_more INTEGER NOT NULL,
            unreadable_rooms INTEGER NOT NULL,
            as_of_ms INTEGER NOT NULL
        )",
        [],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// What of a peer's room is kept: enough to say it exists. No folder, phase,
/// harness or prompt, which would read as current when shown later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRoom {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// As the peer sent it: no `daemon_id` is the peer itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<PeerAttribution>,
    pub archived: bool,
    pub retired: bool,
}

impl From<PeerRoomSummary> for CachedRoom {
    fn from(r: PeerRoomSummary) -> Self {
        Self {
            id: r.room_id,
            name: r.name,
            repo_root: r.repo_root,
            branch: r.branch,
            created_by: r.created_by,
            archived: r.archived,
            retired: r.retired,
        }
    }
}

/// One peer's cached list, in the order it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedRooms {
    pub rooms: Vec<CachedRoom>,
    pub has_more: bool,
    pub unreadable_rooms: u32,
    pub as_of_ms: i64,
}

impl Database {
    /// Replaces what is cached for `daemon_id`.
    pub fn store_peer_rooms(&self, daemon_id: &str, cache: &CachedRooms) -> Result<(), String> {
        let rooms = serde_json::to_string(&cache.rooms).map_err(|e| e.to_string())?;
        self.conn
            .lock()
            .execute(
                "INSERT OR REPLACE INTO peer_rooms
                 (daemon_id, rooms, has_more, unreadable_rooms, as_of_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    daemon_id,
                    rooms,
                    cache.has_more,
                    cache.unreadable_rooms,
                    cache.as_of_ms
                ],
            )
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// The cache of `daemon_id`. A row that does not parse is logged and
    /// reads as none.
    pub fn cached_peer_rooms(&self, daemon_id: &str) -> Result<Option<CachedRooms>, String> {
        let row = self
            .conn
            .lock()
            .query_row(
                "SELECT rooms, has_more, unreadable_rooms, as_of_ms
                 FROM peer_rooms WHERE daemon_id = ?1",
                params![daemon_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                    ))
                },
            )
            .optional();
        let (rooms, has_more, unreadable_rooms, as_of_ms) = match row {
            Ok(Some(row)) => row,
            Ok(None) => return Ok(None),
            Err(
                e @ (rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::IntegralValueOutOfRange(..)),
            ) => {
                tracing::warn!(%daemon_id, error = %e, "peer rooms: unreadable cache row");
                return Ok(None);
            }
            Err(e) => return Err(e.to_string()),
        };
        match serde_json::from_str(&rooms) {
            Ok(rooms) => Ok(Some(CachedRooms {
                rooms,
                has_more,
                unreadable_rooms,
                as_of_ms,
            })),
            Err(e) => {
                // The category only: the message can quote the peer's text.
                tracing::warn!(%daemon_id, error = ?e.classify(), "peer rooms: unreadable cache row");
                Ok(None)
            }
        }
    }

    pub fn delete_peer_rooms(&self, daemon_id: &str) -> Result<(), String> {
        self.conn
            .lock()
            .execute(
                "DELETE FROM peer_rooms WHERE daemon_id = ?1",
                params![daemon_id],
            )
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// The daemons with a cache row, readable or not.
    pub fn cached_peer_ids(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare("SELECT daemon_id FROM peer_rooms ORDER BY daemon_id")
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }
}
