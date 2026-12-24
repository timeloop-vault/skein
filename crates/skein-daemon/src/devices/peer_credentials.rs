//! The peer-credential half of `Devices` (#1108): mint, authenticate, list,
//! the rooms switch, revoke and the expiry sweep. Like the device half: no
//! network, no clock, and nothing here logs a token, a hash or a name.

use skein_proto::peers::PeerChange;
use uuid::Uuid;

use super::{
    CloseReason, Devices, PeerConnectionGuard, PeerToken, RegisterRefusal, TokenCheck, is_expired,
    is_invisible_format, secrets,
};
use crate::db::{PeerCredentialRow, PeerStatus};

const MAX_PEER_NAME_CHARS: usize = 64;
const DEFAULT_PEER_NAME: &str = "daemon";

/// Make peer-supplied text safe to show: one line (any whitespace becomes a
/// space), no control or invisible/bidi characters, trimmed, at most
/// `max_chars` characters. `None` when nothing is left.
#[must_use]
pub fn clean_label(text: &str, max_chars: usize) -> Option<String> {
    let line: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !c.is_control() && !is_invisible_format(c))
        .collect();
    let capped: String = line.trim().chars().take(max_chars).collect();
    let label = capped.trim_end();
    (!label.is_empty()).then(|| label.to_string())
}

/// A successful mint. The token is the secret and exists only here.
pub struct MintedPeer {
    pub credential_id: String,
    pub token: PeerToken,
}

impl std::fmt::Debug for MintedPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MintedPeer")
            .field("credential_id", &self.credential_id)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// A daemon id in canonical lowercase hyphenated form, else `invalid_id`.
fn canonical_daemon_id(id: &str) -> Result<String, String> {
    Uuid::parse_str(id)
        .map(|u| u.to_string())
        .map_err(|_| "invalid_id".to_string())
}

impl Devices {
    /// Create a credential for `peer_daemon_id`, revoking any earlier one and
    /// closing its connection. Errors: `invalid_id`, `self_link`,
    /// `unknown_device` (the minting device is missing, revoked or expired),
    /// else the db's or the random source's message.
    pub fn mint_peer(
        &self,
        own_daemon_id: &str,
        peer_daemon_id: &str,
        name: &str,
        minted_by_device: Option<&str>,
        now_ms: i64,
    ) -> Result<MintedPeer, String> {
        let peer = canonical_daemon_id(peer_daemon_id)?;
        if peer == canonical_daemon_id(own_daemon_id)? {
            return Err("self_link".into());
        }
        let token = PeerToken::generate()?;
        let row = PeerCredentialRow {
            id: Uuid::new_v4().to_string(),
            name: clean_label(name, MAX_PEER_NAME_CHARS)
                .unwrap_or_else(|| DEFAULT_PEER_NAME.to_string()),
            token_hash: secrets::sha256_hex(token.expose()),
            peer_daemon_id: peer,
            minted_by_device_id: minted_by_device.map(str::to_string),
            rooms_allowed: false,
            created_ms: now_ms,
            changed_ms: now_ms,
            last_used_ms: None,
            revoked_ms: None,
        };
        let replaced = self
            .db
            .mint_peer_credential(&row, now_ms)?
            .ok_or("unknown_device")?;
        for id in &replaced {
            self.peer_connections.close(id, CloseReason::Revoked);
        }
        // Also when it replaced an earlier one: the link was minted, not
        // revoked.
        self.announce(&row.peer_daemon_id, &row.name, PeerChange::Minted);
        Ok(MintedPeer {
            credential_id: row.id,
            token,
        })
    }

    /// The peer branch of `authenticate`. The minting device is checked here
    /// too, so a refusal does not wait for a sweep.
    pub(super) fn authenticate_peer(
        &self,
        token_hash: &str,
        now_ms: i64,
    ) -> Result<TokenCheck, String> {
        let Some(row) = self.db.find_peer_credential_by_token_hash(token_hash)? else {
            return Ok(TokenCheck::Unknown);
        };
        if row.revoked_ms.is_some() {
            return Ok(TokenCheck::Revoked);
        }
        if let Some(device_id) = &row.minted_by_device_id {
            match self.db.find_device(device_id)? {
                Some(d) if d.revoked_ms.is_none() => {
                    if is_expired(d.expires_ms, now_ms) {
                        return Ok(TokenCheck::Expired);
                    }
                }
                _ => return Ok(TokenCheck::Revoked),
            }
        }
        self.db.set_peer_credential_last_used(&row.id, now_ms)?;
        Ok(TokenCheck::ActivePeer {
            credential_id: row.id,
            peer_daemon_id: row.peer_daemon_id,
        })
    }

    /// Every credential, revoked ones too, with its status at `now_ms`:
    /// active ones first, then inactive, each oldest first.
    pub fn list_peers(&self, now_ms: i64) -> Result<Vec<(PeerCredentialRow, PeerStatus)>, String> {
        self.db.list_peer_credentials(now_ms)
    }

    /// The rooms switch (D2) of the peer's active credential. Errors:
    /// `invalid_id`, `unknown_daemon`, else the db's message.
    pub fn set_peer_rooms(
        &self,
        peer_daemon_id: &str,
        allowed: bool,
        now_ms: i64,
    ) -> Result<(), String> {
        let peer = canonical_daemon_id(peer_daemon_id)?;
        let changed = self
            .db
            .set_peer_credential_rooms(&peer, allowed, now_ms)?
            .ok_or("unknown_daemon")?;
        let change = if allowed {
            PeerChange::RoomsOn
        } else {
            PeerChange::RoomsOff
        };
        self.announce_each(&changed, change);
        Ok(())
    }

    /// Revoke the peer's credential (only `credential_id` when given) and
    /// close its connection. Idempotent. Errors: `invalid_id`,
    /// `unknown_daemon` (also for a credential id that is not this peer's),
    /// else the db's message. Same order as `revoke`: db, then the registry.
    pub fn revoke_peer(
        &self,
        peer_daemon_id: &str,
        credential_id: Option<&str>,
        now_ms: i64,
    ) -> Result<(), String> {
        let peer = canonical_daemon_id(peer_daemon_id)?;
        let outcome = self
            .db
            .revoke_peer_credentials(&peer, credential_id, now_ms)?
            .ok_or("unknown_daemon")?;
        for id in &outcome.matched {
            self.peer_connections.close(id, CloseReason::Revoked);
        }
        self.announce_each(&outcome.revoked, PeerChange::Revoked);
        Ok(())
    }

    /// Register a pending connection of an authenticated peer credential; it
    /// replaces an earlier one only on [`PeerConnectionGuard::activate`].
    /// Refused `Revoked` when the credential was revoked in this process,
    /// `TooMany` when too many are pending.
    pub fn register_peer_connection(
        &self,
        credential_id: &str,
    ) -> Result<PeerConnectionGuard, RegisterRefusal> {
        self.peer_connections.register(credential_id)
    }

    /// Whether the credential has an activated connection.
    pub fn is_peer_connected(&self, credential_id: &str) -> bool {
        self.peer_connections.is_connected(credential_id)
    }

    /// Revoke the credentials whose minting device is expired (or revoked, or
    /// gone) and close their connections; returns how many connections this
    /// call fired.
    pub fn close_expired_peers(&self, now_ms: i64) -> Result<usize, String> {
        let peers = self.db.revoke_orphaned_peer_credentials(now_ms)?;
        let fired = peers
            .iter()
            .map(|p| self.peer_connections.close(&p.id, CloseReason::Expired))
            .sum();
        self.announce_each(&peers, PeerChange::Revoked);
        Ok(fired)
    }
}
