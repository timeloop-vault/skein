//! Requests that manage daemon-to-daemon links (#1107). A connection from a
//! peer daemon may send none of them.
//!
//! | Request      | Who may call it   |
//! | ------------ | ----------------- |
//! | `mint`       | `Local`, `Remote` |
//! | `link`       | `Local` only      |
//! | `unlink`     | `Local` only      |
//! | `setEnabled` | `Local` only      |
//! | `list`       | `Local`, `Remote` |
//! | `setRooms`   | `Local`, `Remote` |
//! | `revoke`     | `Local`, `Remote` |

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PeersRequest {
    /// Creates a peer credential for the daemon `peer_daemon_id`, as a
    /// `PeerMinted`. `name` is this side's label for the peer.
    Mint {
        peer_daemon_id: String,
        name: String,
    },
    /// Stores the link to a peer and starts dialing it.
    Link(PeerLink),
    /// Deletes a dialed link.
    Unlink { daemon_id: String },
    /// Pauses or resumes a dialed link.
    SetEnabled { daemon_id: String, enabled: bool },
    /// Every link dialed and credential accepted, as a `PeerList`.
    List,
    /// The rooms switch for a peer.
    SetRooms { daemon_id: String, allowed: bool },
    /// Revokes a peer's credential, or only the named one.
    Revoke {
        daemon_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_id: Option<String>,
    },
}

impl PeersRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Mint { .. } => "mint",
            Self::Link(_) => "link",
            Self::Unlink { .. } => "unlink",
            Self::SetEnabled { .. } => "setEnabled",
            Self::List => "list",
            Self::SetRooms { .. } => "setRooms",
            Self::Revoke { .. } => "revoke",
        }
    }
}

/// What a daemon needs to dial a peer. `token` is a SECRET: never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerLink {
    pub daemon_id: String,
    pub address: String,
    pub port: u16,
    /// SHA-256 of the peer certificate's public key, lowercase hex.
    pub key_hash: String,
    pub token: String,
    pub label: String,
}

impl fmt::Debug for PeerLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeerLink")
            .field("daemon_id", &self.daemon_id)
            .field("address", &self.address)
            .field("port", &self.port)
            .field("key_hash", &self.key_hash)
            .field("token", &"<redacted>")
            .field("label", &self.label)
            .finish()
    }
}
