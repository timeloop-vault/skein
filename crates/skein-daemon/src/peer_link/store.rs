//! The links this daemon dials, one owner-only file per peer:
//! `<data_dir>/peers/<daemonId>.json`. It holds the peer token, a SECRET:
//! never logged, never part of an error, not printed by `Debug`.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};

use axum::http::HeaderValue;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use skein_proto::request::PeerLink;
use skein_proto::wire::RemoteEndpoint;
use uuid::Uuid;

use crate::devices::clean_label;
use crate::owner_only_file::{
    create_private_dir, create_private_file, ensure_owner_only, fresh_temp,
};

#[cfg(test)]
mod tests;

/// The directory under the data dir.
pub const PEERS_DIR: &str = "peers";

const FILE_SUFFIX: &str = ".json";
const TEMP_SUFFIX: &str = ".json.tmp";
const MAX_LABEL_CHARS: usize = 64;
pub(super) const DEFAULT_LABEL: &str = "daemon";

/// The file is unreadable, unparseable, inconsistent or not owner-only.
pub const BAD_PEER_FILE: &str = "bad_peer_file";
/// The link names this daemon itself.
pub const SELF_LINK: &str = "self_link";

/// Serializes writes with the leftover-temp cleanup, within the process.
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// One dialed link, as stored.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecord {
    /// The peer's daemon id, canonical lowercase UUID; also the file name.
    pub daemon_id: String,
    /// Host name or IP, no port. An IPv6 literal is stored without brackets.
    pub address: String,
    pub port: u16,
    /// SHA-256 of the peer's TLS public key, lowercase hex.
    pub key_hash: String,
    /// SECRET.
    pub token: String,
    /// This side's name for the peer.
    pub label: String,
    #[serde(default)]
    pub rooms_allowed: bool,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub changed_ms: i64,
}

fn enabled_by_default() -> bool {
    true
}

impl fmt::Debug for PeerRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeerRecord")
            .field("daemon_id", &self.daemon_id)
            .field("address", &self.address)
            .field("port", &self.port)
            .field("key_hash", &self.key_hash)
            .field("token", &"<redacted>")
            .field("label", &self.label)
            .field("rooms_allowed", &self.rooms_allowed)
            .field("enabled", &self.enabled)
            .field("changed_ms", &self.changed_ms)
            .finish()
    }
}

impl PeerRecord {
    /// The record for a new link: rooms off, enabled.
    ///
    /// # Errors
    /// A bare refusal code: `invalid_id` (not a UUID), `self_link` or
    /// `invalid_link` (address, port, key hash or token unusable).
    pub fn from_link(link: PeerLink, own_daemon_id: &str, now_ms: i64) -> Result<Self, String> {
        let daemon_id = canonical_daemon_id(&link.daemon_id)?;
        if daemon_id == canonical_daemon_id(own_daemon_id)? {
            return Err(SELF_LINK.into());
        }
        Self {
            daemon_id,
            address: link.address,
            port: link.port,
            key_hash: link.key_hash,
            token: link.token,
            label: link.label,
            rooms_allowed: false,
            enabled: true,
            changed_ms: now_ms,
        }
        .checked()
        .ok_or_else(|| "invalid_link".into())
    }

    /// Where to dial.
    #[must_use]
    pub fn endpoint(&self) -> RemoteEndpoint {
        let addr = if self.address.contains(':') {
            format!("[{}]:{}", self.address, self.port)
        } else {
            format!("{}:{}", self.address, self.port)
        };
        RemoteEndpoint {
            addr,
            key_hash: self.key_hash.clone(),
            token: self.token.clone(),
        }
    }

    /// The record with address and label in their stored forms, `None` when a
    /// field cannot be dialed with. Says nothing about `daemon_id`.
    fn checked(mut self) -> Option<Self> {
        self.address = usable_address(&self.address)?;
        let key_hash_ok = self.key_hash.len() == 64
            && self
                .key_hash
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        // The header the client will send it in.
        let token_ok = !self.token.is_empty()
            && HeaderValue::from_str(&format!("Bearer {}", self.token)).is_ok();
        if self.port == 0 || !key_hash_ok || !token_ok {
            return None;
        }
        self.label =
            clean_label(&self.label, MAX_LABEL_CHARS).unwrap_or_else(|| DEFAULT_LABEL.to_string());
        Some(self)
    }
}

/// A host name or IP without a port, unbracketed. The rules of the app's host
/// form (app/src-tauri/src/hosts/model.rs, `validate_address`).
fn usable_address(input: &str) -> Option<String> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix('[') {
        let inner = rest.strip_suffix(']')?;
        return inner.parse::<Ipv6Addr>().ok().map(|ip| ip.to_string());
    }
    if let Ok(ip) = s.parse::<Ipv6Addr>() {
        return Some(ip.to_string());
    }
    let ok = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    ok.then(|| s.to_string())
}

/// A daemon id in canonical lowercase hyphenated form, else `invalid_id`. The
/// check of `Devices::mint_peer`, on the dialing side.
pub(super) fn canonical_daemon_id(id: &str) -> Result<String, String> {
    Uuid::parse_str(id)
        .map(|u| u.to_string())
        .map_err(|_| "invalid_id".to_string())
}

fn is_canonical_id(id: &str) -> bool {
    canonical_daemon_id(id).is_ok_and(|c| c == id)
}

fn invalid_id() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid_id")
}

/// One peer file as found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Record(PeerRecord),
    /// Not usable; `reason` is [`BAD_PEER_FILE`] or [`SELF_LINK`].
    Bad {
        daemon_id: String,
        reason: &'static str,
    },
}

impl Loaded {
    #[must_use]
    pub fn daemon_id(&self) -> &str {
        match self {
            Self::Record(r) => &r.daemon_id,
            Self::Bad { daemon_id, .. } => daemon_id,
        }
    }
}

/// The peer files of one data dir.
#[derive(Debug, Clone)]
pub struct PeerStore {
    dir: PathBuf,
}

impl PeerStore {
    /// Touches no disk; the directory is made by the first `save`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(PEERS_DIR),
        }
    }

    fn path(&self, daemon_id: &str) -> PathBuf {
        self.dir.join(format!("{daemon_id}{FILE_SUFFIX}"))
    }

    /// Writes the record's file, replacing an earlier one: an owner-only temp
    /// file, synced, then renamed into place.
    ///
    /// # Errors
    /// `InvalidInput` when `daemon_id` is not a canonical UUID, else the I/O
    /// error.
    pub fn save(&self, record: &PeerRecord) -> io::Result<()> {
        if !is_canonical_id(&record.daemon_id) {
            return Err(invalid_id());
        }
        let bytes = serde_json::to_vec_pretty(record)
            .map_err(|_| io::Error::other("the peer record could not be serialized"))?;
        let _guard = STORE_LOCK.lock();
        create_private_dir(&self.dir)?;
        let path = self.path(&record.daemon_id);
        let tmp = fresh_temp(&path)?;
        let mut file = create_private_file(&tmp)?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let renamed = written.and_then(|()| fs::rename(&tmp, &path));
        if renamed.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        renamed
    }

    /// Removes the peer's file and any leftover temp file. No file is not an
    /// error.
    ///
    /// # Errors
    /// `InvalidInput` when `daemon_id` is not a UUID, else the I/O error.
    pub fn delete(&self, daemon_id: &str) -> io::Result<()> {
        let id = canonical_daemon_id(daemon_id).map_err(|_| invalid_id())?;
        let _guard = STORE_LOCK.lock();
        let path = self.path(&id);
        fresh_temp(&path)?;
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Every peer file, ordered by daemon id. Leftover temp files are deleted
    /// (they can hold a token); other names are ignored. Never fails: a bad
    /// file is a [`Loaded::Bad`], an unreadable directory is logged and empty.
    #[must_use]
    pub fn load_all(&self, own_daemon_id: &str) -> Vec<Loaded> {
        let _guard = STORE_LOCK.lock();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    tracing::warn!("peers: cannot read {}: {e}", self.dir.display());
                }
                return Vec::new();
            }
        };
        let own = canonical_daemon_id(own_daemon_id).ok();
        let mut found = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    tracing::warn!("peers: cannot list an entry: {e}");
                    continue;
                }
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(TEMP_SUFFIX) {
                if let Err(e) = fs::remove_file(entry.path()) {
                    tracing::warn!("peers: cannot delete a leftover temp file: {e}");
                }
                continue;
            }
            let Some(id) = name
                .strip_suffix(FILE_SUFFIX)
                .filter(|id| is_canonical_id(id))
            else {
                tracing::warn!("peers: ignoring {name}, not a peer file name");
                continue;
            };
            let loaded = if own.as_deref() == Some(id) {
                Err(SELF_LINK)
            } else {
                read_record(&entry.path(), id).ok_or(BAD_PEER_FILE)
            };
            found.push(loaded.map_or_else(
                |reason| Loaded::Bad {
                    daemon_id: id.to_string(),
                    reason,
                },
                Loaded::Record,
            ));
        }
        found.sort_by(|a, b| a.daemon_id().cmp(b.daemon_id()));
        found
    }
}

/// The record in `path`, `None` (logged) when it cannot be used. Permissions
/// are checked first: a token others could read is never used.
fn read_record(path: &Path, id: &str) -> Option<PeerRecord> {
    if let Err(e) = ensure_owner_only(path, "the peer file") {
        tracing::warn!("peers: {e}");
        return None;
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::warn!("peers: cannot read the file of {id}: {e}");
            return None;
        }
    };
    let record: PeerRecord = match serde_json::from_slice(&bytes) {
        Ok(record) => record,
        // The error text can quote the content, token included.
        Err(e) => {
            tracing::warn!(
                "peers: the file of {id} does not parse (line {}, column {})",
                e.line(),
                e.column()
            );
            return None;
        }
    };
    let record = (record.daemon_id == id)
        .then_some(record)
        .and_then(PeerRecord::checked);
    if record.is_none() {
        tracing::warn!("peers: the file of {id} has invalid fields");
    }
    record
}
