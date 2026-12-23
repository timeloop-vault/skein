//! Replies of the `peers` request group and the event it broadcasts (#1107).

use std::fmt;

use serde::{Deserialize, Serialize};

/// Name of the event [`PeersChanged`] is broadcast on.
pub const PEERS_CHANGED_EVENT: &str = "skein://peers-changed";

/// The answer to `peers.mint`. `token` is a SECRET: never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerMinted {
    pub credential_id: String,
    pub token: String,
}

impl fmt::Debug for PeerMinted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeerMinted")
            .field("credential_id", &self.credential_id)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Where a link stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeerLinkState {
    Connecting,
    Live,
    Offline,
    Paused,
    Incompatible,
    Refused,
}

/// Which side opened the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeerDirection {
    Dialed,
    Accepted,
}

/// One link dialed or credential accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerEntry {
    pub daemon_id: String,
    pub label: String,
    pub direction: PeerDirection,
    /// Accepted links only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
    /// Accepted links only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minted_by_device_id: Option<String>,
    pub state: PeerLinkState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub rooms_allowed: bool,
    /// Epoch ms of the last change.
    pub changed_ms: u64,
}

/// The answer to `peers.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerList {
    pub peers: Vec<PeerEntry>,
}

/// What happened to a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeerChange {
    Linked,
    Unlinked,
    Paused,
    Resumed,
    RoomsOn,
    RoomsOff,
    Minted,
    Revoked,
    State,
}

/// One change to a link. Never add a top-level `daemon` or `seq` field: the
/// app and the event sink write those.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeersChanged {
    pub daemon_id: String,
    pub label: String,
    pub change: PeerChange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<PeerLinkState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests;
