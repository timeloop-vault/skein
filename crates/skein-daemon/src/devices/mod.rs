//! Paired remote devices (#977): device tokens, the pairing-code lifecycle and
//! the expiry check. Self-contained: no network, no clock (callers pass
//! `now_ms`), nothing here logs a token, a code or a hash of either.
//!
//! Deliberately NO failed-attempt rule: a wrong code neither voids nor
//! consumes the open pairing, or any network peer could burn it. Only the
//! correct code consumes it.

use std::sync::Arc;

use parking_lot::Mutex;
use subtle::ConstantTimeEq;

use crate::db::{Database, DeviceRow};

mod secrets;

pub use secrets::{DeviceToken, PairingCode};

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
    pub token: DeviceToken,
}

impl std::fmt::Debug for PairedDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairedDevice")
            .field("device_id", &self.device_id)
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
    Active { device_id: String },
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
        let open = {
            let mut slot = self.pairing.lock();
            let Some(p) = slot.as_ref() else {
                return Err(RedeemRefusal::NoOpenPairing);
            };
            if is_expired(Some(p.expires_ms), now_ms) {
                *slot = None;
                return Err(RedeemRefusal::Expired);
            }
            let presented = secrets::sha256(code.as_bytes());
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
                name,
                token_hash: secrets::sha256_hex(token.expose()),
                created_ms: now_ms,
                last_used_ms: None,
                expires_ms: open.token_ttl_ms.map(|t| now_ms.saturating_add(t)),
                revoked_ms: None,
            })
            .map_err(RedeemRefusal::Internal)?;
        Ok(PairedDevice {
            device_id: id,
            token,
        })
    }

    /// Resolve a presented token. Revoked beats expired; an active hit
    /// records `last_used_ms`.
    pub fn authenticate(&self, token: &str, now_ms: i64) -> Result<TokenCheck, String> {
        let Some(row) = self
            .db
            .find_device_by_token_hash(&secrets::sha256_hex(token))?
        else {
            return Ok(TokenCheck::Unknown);
        };
        if row.revoked_ms.is_some() {
            return Ok(TokenCheck::Revoked);
        }
        if is_expired(row.expires_ms, now_ms) {
            return Ok(TokenCheck::Expired);
        }
        self.db.set_device_last_used(&row.id, now_ms)?;
        Ok(TokenCheck::Active { device_id: row.id })
    }

    /// Every device, oldest first.
    pub fn list(&self) -> Result<Vec<DeviceRow>, String> {
        self.db.list_devices()
    }

    /// Revoke a device. Idempotent: the first `revoked_ms` stays.
    pub fn revoke(&self, device_id: &str, now_ms: i64) -> Result<(), String> {
        if self.db.revoke_device(device_id, now_ms)? {
            Ok(())
        } else {
            Err("unknown_device".into())
        }
    }
}

#[cfg(test)]
mod tests;
