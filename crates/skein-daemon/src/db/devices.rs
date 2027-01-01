//! Paired remote devices (`devices`, #977). Only the SHA-256 of a device
//! token is stored. The db reads no clock: callers pass `now_ms`.

use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde::de::value::{Error as ValueError, StrDeserializer};
use skein_proto::wire::ClientKind;

use super::{Database, PeerRef};

/// One row of `devices`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    /// Lowercase hex SHA-256 of the token.
    pub token_hash: String,
    pub created_ms: i64,
    pub last_used_ms: Option<i64>,
    pub expires_ms: Option<i64>,
    pub revoked_ms: Option<i64>,
    /// What the device's last hello said it is (#1210). Display only.
    pub kind: Option<ClientKind>,
}

impl std::fmt::Debug for DeviceRow {
    /// The token hash is a credential equivalent for lookups; never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceRow")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("token_hash", &"<redacted>")
            .field("created_ms", &self.created_ms)
            .field("last_used_ms", &self.last_used_ms)
            .field("expires_ms", &self.expires_ms)
            .field("revoked_ms", &self.revoked_ms)
            .field("kind", &self.kind)
            .finish()
    }
}

const COLUMNS: &str =
    "id, name, token_hash, created_ms, last_used_ms, expires_ms, revoked_ms, kind";

fn row_to_device(row: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceRow> {
    Ok(DeviceRow {
        id: row.get(0)?,
        name: row.get(1)?,
        token_hash: row.get(2)?,
        created_ms: row.get(3)?,
        last_used_ms: row.get(4)?,
        expires_ms: row.get(5)?,
        revoked_ms: row.get(6)?,
        kind: row.get::<_, Option<String>>(7)?.and_then(|s| kind_of(&s)),
    })
}

/// The stored text is the wire name; one this build does not know reads as
/// no kind.
fn kind_of(s: &str) -> Option<ClientKind> {
    ClientKind::deserialize(StrDeserializer::<ValueError>::new(s)).ok()
}

fn kind_name(kind: ClientKind) -> Result<String, String> {
    match serde_json::to_value(kind).map_err(|e| e.to_string())? {
        serde_json::Value::String(s) => Ok(s),
        other => Err(format!("client kind is not a string: {other}")),
    }
}

impl Database {
    pub fn insert_device(&self, d: &DeviceRow) -> Result<(), String> {
        let kind = d.kind.map(kind_name).transpose()?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO devices \
             (id, name, token_hash, created_ms, last_used_ms, expires_ms, revoked_ms, kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                d.id,
                d.name,
                d.token_hash,
                d.created_ms,
                d.last_used_ms,
                d.expires_ms,
                d.revoked_ms,
                kind,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The device whose token hashes to `token_hash` (SQL equality).
    pub fn find_device_by_token_hash(&self, token_hash: &str) -> Result<Option<DeviceRow>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM devices WHERE token_hash = ?1"),
            params![token_hash],
            row_to_device,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// Every device, oldest first.
    pub fn list_devices(&self) -> Result<Vec<DeviceRow>, String> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM devices ORDER BY created_ms ASC, rowid ASC"
            ))
            .map_err(|e| e.to_string())?;
        stmt.query_map([], row_to_device)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// The device with this id.
    pub fn find_device(&self, id: &str) -> Result<Option<DeviceRow>, String> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM devices WHERE id = ?1"),
            params![id],
            row_to_device,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// Mark a device revoked, unless it already is (the first `revoked_ms`
    /// stays), and in the same transaction every peer credential it minted
    /// that is not revoked yet (#1108). Returns those credentials, or `None`
    /// when the device id is unknown.
    pub fn revoke_device(&self, id: &str, now_ms: i64) -> Result<Option<Vec<PeerRef>>, String> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE devices SET revoked_ms = ?2 WHERE id = ?1 AND revoked_ms IS NULL",
            params![id, now_ms],
        )
        .map_err(|e| e.to_string())?;
        let exists: Option<i64> = tx
            .query_row("SELECT 1 FROM devices WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            return Ok(None);
        }
        let credentials = super::peer_credentials::revoke_minted_by(&tx, id, now_ms)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(credentials))
    }

    pub fn set_device_last_used(&self, id: &str, now_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE devices SET last_used_ms = ?2 WHERE id = ?1",
            params![id, now_ms],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Writes only when the kind differs from the stored one; returns whether
    /// it did.
    pub fn set_device_kind(&self, id: &str, kind: ClientKind) -> Result<bool, String> {
        let kind = kind_name(kind)?;
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "UPDATE devices SET kind = ?2 WHERE id = ?1 AND kind IS NOT ?2",
                params![id, kind],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }
}
