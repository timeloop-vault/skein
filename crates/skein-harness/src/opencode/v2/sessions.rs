//! opencode v2's stored sessions: the `session_v2` table of `opencode.db`
//! (#1128).

use rusqlite::Connection;

use crate::opencode::Result;
use crate::opencode::presence::table_exists;

#[cfg(test)]
mod tests;

/// One `session_v2` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V2Session {
    pub id: String,
    /// The session that spawned this one, for subagent sessions.
    pub parent_id: Option<String>,
    pub directory: String,
    pub agent: Option<String>,
    /// Epoch ms.
    pub time_created: i64,
    /// Epoch ms.
    pub time_updated: i64,
    /// Epoch ms, set when the session is archived.
    pub time_archived: Option<i64>,
}

/// Top-level sessions (no parent) whose `directory` is `dir`, newest
/// `time_created` first, ties by id. A database with no `session_v2` table
/// (v1 only) reads as empty, never as an error.
///
/// Archived sessions are included and `time_archived` tells them apart. This
/// differs from v1's
/// [`session_ids_for_directory`](crate::opencode::session_ids_for_directory),
/// which leaves them out.
///
/// The folder match is an exact string match, so the caller passes the path as
/// opencode stored it. On Windows that was observed to be a drive letter in
/// upper case, forward slashes and no trailing separator (`C:/w/proj`); a
/// backslash path matches nothing.
///
/// # Errors
/// A sqlite failure other than a missing table.
pub fn root_sessions_for_directory(conn: &Connection, dir: &str) -> Result<Vec<V2Session>> {
    if !table_exists(conn, "session_v2")? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, directory, agent, time_created, time_updated, time_archived \
         FROM session_v2 WHERE parent_id IS NULL AND directory = ?1 \
         ORDER BY time_created DESC, id",
    )?;
    let rows = stmt.query_map([dir], |r| {
        Ok(V2Session {
            id: r.get(0)?,
            parent_id: r.get(1)?,
            directory: r.get(2)?,
            agent: r.get(3)?,
            time_created: r.get(4)?,
            time_updated: r.get(5)?,
            time_archived: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
