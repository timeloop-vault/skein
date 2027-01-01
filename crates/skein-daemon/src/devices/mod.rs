//! Paired remote devices (#977): device tokens, the pairing-code lifecycle and
//! the expiry check. Self-contained: no network, no clock (callers pass
//! `now_ms`), nothing here logs a token, a code or a hash of either.
//!
//! Deliberately NO failed-attempt rule: a wrong code neither voids nor
//! consumes the open pairing, or any network peer could burn it. Only the
//! correct code consumes it.
//!
//! The connection registry (`connections`) tracks each device's live
//! connections in memory, so revoke and expiry can close them; it too has no
//! network and no clock.
//!
//! Peer credentials (#1108), the tokens of linked daemons, live beside them in
//! `peer_credentials` (the store's methods) and `peer_connections` (their live
//! connections). Every change to one is announced as `skein://peers-changed`
//! (`peer_events`, #1109).

use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use skein_proto::wire::ClientKind;
use subtle::ConstantTimeEq;

use crate::client_router::LiveHook;
use crate::db::{Database, DeviceRow};
use crate::event_sink::SharedEventSink;

mod connections;
mod peer_connections;
mod peer_credentials;
mod peer_events;
mod secrets;

use connections::ConnectionRegistry;
pub use connections::{CloseReason, ConnectionGuard, RegisterRefusal};
pub use peer_connections::PeerConnectionGuard;
use peer_connections::PeerConnectionRegistry;
pub use peer_credentials::{MintedPeer, clean_label};
pub(crate) use secrets::random_bytes;
pub use secrets::{DeviceToken, PairingCode, PeerToken};

/// How long a pairing code works.
pub const PAIRING_CODE_TTL_MS: i64 = 5 * 60 * 1000;
/// Longest token life a host may ask for.
const MAX_EXPIRES_IN_SECS: u64 = 10 * 365 * 24 * 60 * 60;
const MAX_NAME_CHARS: usize = 64;
const DEFAULT_DEVICE_NAME: &str = "device";

/// `None` never expires; otherwise expired when `now_ms >= expires_ms`.
pub fn is_expired(expires_ms: Option<i64>, now_ms: i64) -> bool {
    expires_ms.is_some_and(|e| now_ms >= e)
}

/// The pairing just opened. The code is the secret.
pub struct OpenedPairing {
    pub code: PairingCode,
    pub expires_ms: i64,
}

impl std::fmt::Debug for OpenedPairing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedPairing")
            .field("code", &"<redacted>")
            .field("expires_ms", &self.expires_ms)
            .finish()
    }
}

/// A successful redeem. The token is the secret and exists only here.
pub struct PairedDevice {
    pub device_id: String,
    /// The stored name.
    pub name: String,
    pub token: DeviceToken,
}

impl std::fmt::Debug for PairedDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairedDevice")
            .field("device_id", &self.device_id)
            .field("name", &self.name)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Why a redeem was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedeemRefusal {
    NoOpenPairing,
    WrongCode,
    Expired,
    InvalidName,
    Internal(String),
}

impl RedeemRefusal {
    pub fn as_code(&self) -> &'static str {
        match self {
            Self::NoOpenPairing => "no_open_pairing",
            Self::WrongCode => "wrong_code",
            Self::Expired => "expired",
            Self::InvalidName => "invalid_name",
            Self::Internal(_) => "internal",
        }
    }
}

/// What a presented device token resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenCheck {
    Active {
        device_id: String,
        expires_ms: Option<i64>,
    },
    /// A peer credential (#1108), whose minting device (if any) is active.
    ActivePeer {
        credential_id: String,
        peer_daemon_id: String,
    },
    Unknown,
    Revoked,
    Expired,
}

/// The one open pairing. Holds only the SHA-256 of the code.
struct OpenPairing {
    code_hash: [u8; 32],
    expires_ms: i64,
    name: Option<String>,
    token_ttl_ms: Option<i64>,
}

/// The device store and the open pairing. Cheap to clone; clones share both.
#[derive(Clone)]
pub struct Devices {
    db: Arc<Database>,
    pairing: Arc<Mutex<Option<OpenPairing>>>,
    connections: Arc<ConnectionRegistry>,
    peer_connections: Arc<PeerConnectionRegistry>,
    /// Where peer credential changes are announced; unset announces nothing.
    events: Arc<OnceLock<SharedEventSink>>,
    /// Told the peer daemon of each credential revoked; unset tells nobody.
    unlinked: Arc<OnceLock<LiveHook>>,
}

/// Bidirectional and invisible format characters: not `is_control`, but they
/// can reorder or hide text in the terminal table `skeind devices` prints.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
    )
}

fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    let n = name.chars().count();
    let ok = (1..=MAX_NAME_CHARS).contains(&n)
        && !name
            .chars()
            .any(|c| c.is_control() || is_invisible_format(c));
    ok.then(|| name.to_string())
}

impl Devices {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            pairing: Arc::new(Mutex::new(None)),
            connections: Arc::new(ConnectionRegistry::default()),
            peer_connections: Arc::new(PeerConnectionRegistry::default()),
            events: Arc::new(OnceLock::new()),
            unlinked: Arc::new(OnceLock::new()),
        }
    }

    /// The one rule for a pairing request's name and token life: the trimmed
    /// name and the life in ms, or `invalid_name` / `invalid_expiry`.
    /// `open_pairing` applies it too; a caller that has work to do first (a
    /// key to make) calls it before that work.
    pub fn validate_pairing_request(
        name: Option<&str>,
        expires_in_secs: Option<u64>,
    ) -> Result<(Option<String>, Option<i64>), String> {
        let name = match name {
            Some(n) => Some(valid_name(n).ok_or("invalid_name")?),
            None => None,
        };
        let token_ttl_ms = match expires_in_secs {
            Some(s) if s == 0 || s > MAX_EXPIRES_IN_SECS => return Err("invalid_expiry".into()),
            Some(s) => Some(i64::try_from(s * 1000).map_err(|_| "invalid_expiry")?),
            None => None,
        };
        Ok((name, token_ttl_ms))
    }

    /// Open a pairing, voiding any earlier one.
    #[allow(clippy::needless_pass_by_value)] // the owned name is the public signature
    pub fn open_pairing(
        &self,
        name: Option<String>,
        expires_in_secs: Option<u64>,
        now_ms: i64,
    ) -> Result<OpenedPairing, String> {
        let (name, token_ttl_ms) =
            Self::validate_pairing_request(name.as_deref(), expires_in_secs)?;
        let code = PairingCode::generate()?;
        let expires_ms = now_ms.saturating_add(PAIRING_CODE_TTL_MS);
        *self.pairing.lock() = Some(OpenPairing {
            code_hash: secrets::sha256(code.expose().as_bytes()),
            expires_ms,
            name,
            token_ttl_ms,
        });
        Ok(OpenedPairing { code, expires_ms })
    }

    /// Trade the open pairing's code for a device token. The check and the
    /// take happen under one lock, so two redeems cannot both win.
    pub fn redeem(
        &self,
        code: &str,
        device_name: Option<&str>,
        now_ms: i64,
    ) -> Result<PairedDevice, RedeemRefusal> {
        // Hashed first, before the lock and before looking at whether a
        // pairing is open: "no pairing" costs the same hashing as "wrong code".
        let presented = secrets::sha256(code.as_bytes());
        let open = {
            let mut slot = self.pairing.lock();
            let Some(p) = slot.as_ref() else {
                return Err(RedeemRefusal::NoOpenPairing);
            };
            if is_expired(Some(p.expires_ms), now_ms) {
                *slot = None;
                return Err(RedeemRefusal::Expired);
            }
            if !bool::from(presented.ct_eq(&p.code_hash)) {
                return Err(RedeemRefusal::WrongCode);
            }
            // The host's name wins; a bad client name is refused before the
            // code is spent, since the caller proved the code.
            if p.name.is_none()
                && let Some(n) = device_name
                && valid_name(n).is_none()
            {
                return Err(RedeemRefusal::InvalidName);
            }
            slot.take().expect("checked above")
        };
        let name = open
            .name
            .or_else(|| device_name.and_then(valid_name))
            .unwrap_or_else(|| DEFAULT_DEVICE_NAME.to_string());
        // From here the pairing is spent whatever happens (fail closed).
        let token = DeviceToken::generate().map_err(RedeemRefusal::Internal)?;
        let id = uuid::Uuid::new_v4().to_string();
        self.db
            .insert_device(&DeviceRow {
                id: id.clone(),
                name: name.clone(),
                token_hash: secrets::sha256_hex(token.expose()),
                created_ms: now_ms,
                last_used_ms: None,
                expires_ms: open.token_ttl_ms.map(|t| now_ms.saturating_add(t)),
                revoked_ms: None,
                kind: None,
            })
            .map_err(RedeemRefusal::Internal)?;
        Ok(PairedDevice {
            device_id: id,
            name,
            token,
        })
    }

    /// Resolve a presented token: a device token first, and only when it is
    /// no device's, a peer credential's. Revoked beats expired; an active hit
    /// records `last_used_ms`.
    pub fn authenticate(&self, token: &str, now_ms: i64) -> Result<TokenCheck, String> {
        let token_hash = secrets::sha256_hex(token);
        let Some(row) = self.db.find_device_by_token_hash(&token_hash)? else {
            return self.authenticate_peer(&token_hash, now_ms);
        };
        if row.revoked_ms.is_some() {
            return Ok(TokenCheck::Revoked);
        }
        if is_expired(row.expires_ms, now_ms) {
            return Ok(TokenCheck::Expired);
        }
        self.db.set_device_last_used(&row.id, now_ms)?;
        Ok(TokenCheck::Active {
            device_id: row.id,
            expires_ms: row.expires_ms,
        })
    }

    /// Keeps what the device's hello says it is (#1210); the last one wins.
    /// Display only, so nothing may be decided from it.
    pub fn record_kind(&self, device_id: &str, kind: ClientKind) -> Result<(), String> {
        self.db.set_device_kind(device_id, kind).map(drop)
    }

    /// Every device, oldest first.
    pub fn list(&self) -> Result<Vec<DeviceRow>, String> {
        self.db.list_devices()
    }

    /// Revoke a device and every peer credential it minted (#1108, D7).
    /// Idempotent: the first `revoked_ms` stays.
    ///
    /// Order is the point: the db write comes first, then the revoked marker
    /// and the fire of every live connection in ONE critical section of the
    /// registry lock, and `register_connection` checks the marker under that
    /// same lock. A connection that authenticated before the db write and
    /// registers before the lock section is fired by it; one that registers
    /// after finds the marker and is refused. So every interleaving of
    /// "authenticate, then register" against "revoke" ends refused or fired.
    /// The credentials follow the same order: one db transaction for the
    /// device and its credentials, then the device registry, then each
    /// credential in the peer registry.
    pub fn revoke(&self, device_id: &str, now_ms: i64) -> Result<(), String> {
        let Some(credentials) = self.db.revoke_device(device_id, now_ms)? else {
            return Err("unknown_device".into());
        };
        self.connections.revoke(device_id);
        for peer in &credentials {
            self.peer_connections.close(&peer.id, CloseReason::Revoked);
        }
        self.revoked(&credentials);
        Ok(())
    }

    /// Register a live connection of an authenticated device. Refused when the
    /// device was revoked in this process or already has `max_per_device`.
    pub fn register_connection(
        &self,
        device_id: &str,
        expires_ms: Option<i64>,
        max_per_device: usize,
    ) -> Result<ConnectionGuard, RegisterRefusal> {
        self.connections
            .register(device_id, expires_ms, max_per_device)
    }

    /// How many live connections the device has.
    pub fn connection_count(&self, device_id: &str) -> usize {
        self.connections.count(device_id)
    }

    /// How many devices have at least one live connection.
    pub fn connected_device_count(&self) -> usize {
        self.connections.device_count()
    }

    /// Fire every live connection whose token has expired; returns how many
    /// this call fired. The guards' drops remove them.
    pub fn close_expired(&self, now_ms: i64) -> usize {
        self.connections.close_expired(now_ms)
    }
}

#[cfg(test)]
mod connections_tests;
#[cfg(test)]
mod peer_connections_tests;
#[cfg(test)]
mod peer_credentials_tests;
#[cfg(test)]
mod peer_events_tests;
#[cfg(test)]
mod tests;
