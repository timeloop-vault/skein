//! What a bearer token admitted: a paired device or a peer daemon (#1108),
//! and the registered connection a revoke, an expiry or (for a peer) a newer
//! activated connection closes. Only ids are logged, never a token.

use std::net::SocketAddr;

use crate::devices::{CloseReason, ConnectionGuard, PeerConnectionGuard};
use crate::dispatch::ConnectionOrigin;

pub(super) enum Admitted {
    Device {
        device_id: String,
        expires_ms: Option<i64>,
    },
    Peer {
        credential_id: String,
        peer_daemon_id: String,
    },
}

impl Admitted {
    pub(super) fn origin(&self) -> ConnectionOrigin {
        match self {
            Self::Device { device_id, .. } => ConnectionOrigin::Remote {
                device_id: device_id.clone(),
            },
            Self::Peer {
                credential_id,
                peer_daemon_id,
            } => ConnectionOrigin::Peer {
                peer_daemon_id: peer_daemon_id.clone(),
                credential_id: Some(credential_id.clone()),
            },
        }
    }

    /// One `info` line about this connection.
    pub(super) fn log(&self, peer: SocketAddr, what: &str, reason: Option<&str>) {
        match self {
            Self::Device { device_id, .. } => {
                tracing::info!(%peer, %device_id, reason, "{what}");
            }
            Self::Peer {
                credential_id,
                peer_daemon_id,
            } => tracing::info!(
                %peer,
                peer_daemon = %peer_daemon_id,
                credential = %credential_id,
                reason,
                "{what}"
            ),
        }
    }
}

/// The registered connection; dropping it removes it.
pub(super) enum Registered {
    Device(ConnectionGuard),
    Peer(PeerConnectionGuard),
}

impl Registered {
    /// The registration that an accepted hello activates, if it has one.
    pub(super) fn peer(&self) -> Option<&PeerConnectionGuard> {
        match self {
            Self::Device(_) => None,
            Self::Peer(guard) => Some(guard),
        }
    }

    /// Resolves to the WebSocket close reason when the connection must close.
    pub(super) async fn closed(&self) -> &'static str {
        let reason = match self {
            Self::Device(guard) => guard.closed().await,
            Self::Peer(guard) => guard.closed().await,
        };
        match reason {
            CloseReason::Revoked => "revoked",
            CloseReason::Expired => "expired",
            CloseReason::Replaced => "replaced",
        }
    }
}
