//! Credentials of linked daemons (`peer_credentials`, #1108). Only the SHA-256
//! of a token is stored. The db reads no clock: callers pass `now_ms`.
//!
//! A credential is **active** when it is not revoked and either no device
//! minted it, or that device exists and is neither revoked nor expired at
//! `now_ms`. A missing device row is inactive. An inactive one is
//! [`PeerStatus::Expired`] when only its minting device's expiry ended it, else
//! [`PeerStatus::Revoked`] (also after the expiry sweep has revoked it).

use rusqlite::{Connection, OptionalExtension, params};

use super::Database;

/// One row of `peer_credentials`.
#[derive(Clone, PartialEq, Eq)]
pub struct PeerCredentialRow {
    pub id: String,
    pub name: String,
    /// Lowercase hex SHA-256 of the token.
    pub token_hash: String,
    /// Canonical lowercase hyphenated UUID.
    pub peer_daemon_id: String,
    pub minted_by_device_id: Option<String>,
    pub rooms_allowed: bool,
    pub created_ms: i64,
    pub changed_ms: i64,
    pub last_used_ms: Option<i64>,
    pub revoked_ms: Option<i64>,
}

impl std::fmt::Debug for PeerCredentialRow {
    /// The token hash is a credential equivalent for lookups; never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeerCredentialRow")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("token_hash", &"<redacted>")
            .field("peer_daemon_id", &self.peer_daemon_id)
            .field("minted_by_device_id", &self.minted_by_device_id)
            .field("rooms_allowed", &self.rooms_allowed)
            .field("created_ms", &self.created_ms)
            .field("changed_ms", &self.changed_ms)
            .field("last_used_ms", &self.last_used_ms)
            .field("revoked_ms", &self.revoked_ms)
            .finish()
    }
}

/// A credential a write just changed: what an event about it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRef {
    pub id: String,
    pub peer_daemon_id: String,
    pub name: String,
}

/// What [`Database::revoke_peer_credentials`] touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedPeers {
    /// Every matching credential id, already revoked ones too.
    pub matched: Vec<String>,
    /// Those this call revoked.
    pub revoked: Vec<PeerRef>,
}

/// Where a stored credential stands at a given time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerStatus {
    Active,
    Revoked,
    Expired,
}

const COLUMNS: &str = "id, name, token_hash, peer_daemon_id, minted_by_device_id, \
     rooms_allowed, created_ms, changed_ms, last_used_ms, revoked_ms";

/// The "active" rule of the module doc; `?1` is `now_ms`.
const ACTIVE: &str = "revoked_ms IS NULL AND (minted_by_device_id IS NULL OR EXISTS (\
     SELECT 1 FROM devices d WHERE d.id = peer_credentials.minted_by_device_id \
     AND d.revoked_ms IS NULL AND (d.expires_ms IS NULL OR d.expires_ms > ?1)))";

fn row_to_peer(row: &rusqlite::Row<'_>) -> rusqlite::Result<PeerCredentialRow> {
    Ok(PeerCredentialRow {
        id: row.get(0)?,
        name: row.get(1)?,
        token_hash: row.get(2)?,
        peer_daemon_id: row.get(3)?,
        minted_by_device_id: row.get(4)?,
        rooms_allowed: row.get(5)?,
        created_ms: row.get(6)?,
        changed_ms: row.get(7)?,
        last_used_ms: row.get(8)?,
        revoked_ms: row.get(9)?,
    })
}

fn ids(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<String>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    stmt.query_map(args, |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// The rows of a statement that selects or returns
/// `id, peer_daemon_id, name`.
fn refs(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<PeerRef>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    stmt.query_map(args, |r| {
        Ok(PeerRef {
            id: r.get(0)?,
            peer_daemon_id: r.get(1)?,
            name: r.get(2)?,
        })
    })
    .map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())
}

/// Revoke the un-revoked credentials a device minted; returns them. Runs
/// inside the caller's transaction (`revoke_device`).
pub(super) fn revoke_minted_by(
    conn: &Connection,
    device_id: &str,
    now_ms: i64,
) -> Result<Vec<PeerRef>, String> {
    refs(
        conn,
        "UPDATE peer_credentials SET revoked_ms = ?2, changed_ms = ?2 \
         WHERE minted_by_device_id = ?1 AND revoked_ms IS NULL \
         RETURNING id, peer_daemon_id, name",
        params![device_id, now_ms],
    )
}

impl Database {
    /// Store a new credential, in one transaction: check that the minting
    /// device (if any) is active at `now_ms`, revoke the peer daemon's earlier
    /// credentials, insert. `row.rooms_allowed` is ignored: a new credential
    /// starts with the switch off. Returns the ids it revoked, or `None`, with
    /// nothing written, when the minting device is not active.
    pub fn mint_peer_credential(
        &self,
        row: &PeerCredentialRow,
        now_ms: i64,
    ) -> Result<Option<Vec<String>>, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if let Some(device) = &row.minted_by_device_id {
            let active: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM devices WHERE id = ?1 AND revoked_ms IS NULL \
                     AND (expires_ms IS NULL OR expires_ms > ?2)",
                    params![device, now_ms],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if active.is_none() {
                return Ok(None);
            }
        }
        let revoked = ids(
            &tx,
            "UPDATE peer_credentials SET revoked_ms = ?2, changed_ms = ?2 \
             WHERE peer_daemon_id = ?1 AND revoked_ms IS NULL RETURNING id",
            params![row.peer_daemon_id, now_ms],
        )?;
        tx.execute(
            "INSERT INTO peer_credentials \
             (id, name, token_hash, peer_daemon_id, minted_by_device_id, \
              rooms_allowed, created_ms, changed_ms, last_used_ms, revoked_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9)",
            params![
                row.id,
                row.name,
                row.token_hash,
                row.peer_daemon_id,
                row.minted_by_device_id,
                row.created_ms,
                row.changed_ms,
                row.last_used_ms,
                row.revoked_ms,
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(revoked))
    }

    /// The credential whose token hashes to `token_hash`, active or not.
    pub fn find_peer_credential_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<PeerCredentialRow>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM peer_credentials WHERE token_hash = ?1"),
            params![token_hash],
            row_to_peer,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn set_peer_credential_last_used(&self, id: &str, now_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE peer_credentials SET last_used_ms = ?2 WHERE id = ?1",
            params![id, now_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Every credential, revoked ones too, with its status at `now_ms`:
    /// active ones first, then inactive, each oldest first.
    pub fn list_peer_credentials(
        &self,
        now_ms: i64,
    ) -> Result<Vec<(PeerCredentialRow, PeerStatus)>, String> {
        let conn = self.conn.lock();
        // Not active and not revoked, with its device there and not revoked:
        // only the device's expiry is left.
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {COLUMNS}, CASE WHEN {ACTIVE} THEN 0 \
                 WHEN revoked_ms IS NULL AND EXISTS (SELECT 1 FROM devices d \
                 WHERE d.id = peer_credentials.minted_by_device_id \
                 AND d.revoked_ms IS NULL) THEN 1 ELSE 2 END \
                 FROM peer_credentials ORDER BY NOT ({ACTIVE}), created_ms ASC, rowid ASC"
            ))
            .map_err(|e| e.to_string())?;
        stmt.query_map(params![now_ms], |row| {
            let status = match row.get::<_, i64>(10)? {
                0 => PeerStatus::Active,
                1 => PeerStatus::Expired,
                _ => PeerStatus::Revoked,
            };
            Ok((row_to_peer(row)?, status))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
    }

    /// Set the rooms switch of the peer daemon's active credential.
    /// `changed_ms` moves only when the value changes. Returns the credentials
    /// whose value changed, or `None` when no active credential exists.
    pub fn set_peer_credential_rooms(
        &self,
        peer_daemon_id: &str,
        allowed: bool,
        now_ms: i64,
    ) -> Result<Option<Vec<PeerRef>>, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let active = ids(
            &tx,
            &format!("SELECT id FROM peer_credentials WHERE peer_daemon_id = ?2 AND {ACTIVE}"),
            params![now_ms, peer_daemon_id],
        )?;
        let mut changed = Vec::new();
        for id in &active {
            changed.extend(refs(
                &tx,
                "UPDATE peer_credentials SET rooms_allowed = ?2, changed_ms = ?3 \
                 WHERE id = ?1 AND rooms_allowed <> ?2 RETURNING id, peer_daemon_id, name",
                params![id, allowed, now_ms],
            )?);
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok((!active.is_empty()).then_some(changed))
    }

    /// Revoke the peer daemon's credentials, or only `credential_id` of them.
    /// Idempotent: the first `revoked_ms` stays. Returns every matching id,
    /// already revoked ones too (their connections are to be closed), and
    /// those this call revoked, or `None` when the peer has no such row.
    pub fn revoke_peer_credentials(
        &self,
        peer_daemon_id: &str,
        credential_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<RevokedPeers>, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let matched = ids(
            &tx,
            "SELECT id FROM peer_credentials \
             WHERE peer_daemon_id = ?1 AND (?2 IS NULL OR id = ?2)",
            params![peer_daemon_id, credential_id],
        )?;
        let revoked = refs(
            &tx,
            "UPDATE peer_credentials SET revoked_ms = ?3, changed_ms = ?3 \
             WHERE peer_daemon_id = ?1 AND (?2 IS NULL OR id = ?2) AND revoked_ms IS NULL \
             RETURNING id, peer_daemon_id, name",
            params![peer_daemon_id, credential_id, now_ms],
        )?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok((!matched.is_empty()).then_some(RevokedPeers { matched, revoked }))
    }

    /// The expiry sweep: revoke every un-revoked credential whose minting
    /// device is expired, revoked or gone at `now_ms`; returns them.
    pub fn revoke_orphaned_peer_credentials(&self, now_ms: i64) -> Result<Vec<PeerRef>, String> {
        let conn = self.conn.lock();
        refs(
            &conn,
            &format!(
                "UPDATE peer_credentials SET revoked_ms = ?1, changed_ms = ?1 \
                 WHERE revoked_ms IS NULL AND NOT ({ACTIVE}) \
                 RETURNING id, peer_daemon_id, name"
            ),
            params![now_ms],
        )
    }
}
