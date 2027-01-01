//! Routes what the daemon asks of a client by what the client can do (#797).
//!
//! A client is the app's own webview (the in-process seams, [`ClientRequests`]
//! and [`WebviewCapture`]) or a peer connected over the socket, which announced
//! [`Capability`]s in its hello. The agent API asks the router instead of one
//! fixed client: a `design.*` verb goes to every client that can answer it
//! (first success wins), the `files.dirty` question to every client that has
//! buffers (all must answer), a screenshot to the first that can capture.
//!
//! The local client counts as having every capability except
//! [`Capability::Peer`] (#1107: it is no peer daemon), and only while its
//! seam says it is attached. A peer is added with [`ClientRouter::add_peer`]
//! and removed by dropping its [`PeerHandle`]; the socket server hooks it up
//! in the next step.
//!
//! A [`LiveHook`] set with [`ClientRouter::set_live_hook`] hears of each peer
//! daemon's connection once it is registered.

mod ask;
mod capture;
mod peers;
#[cfg(test)]
pub(crate) mod tests;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use skein_proto::wire::{Capability, ClientKind};

pub use ask::{
    Leg, NO_WEBVIEW, all_answers, first_success, first_success_with_responder, is_unavailable,
};
pub use peers::{CallError, Closing, LiveHook, Peer, PeerHandle, PeerSender};

use crate::agent_api::client::{ClientRequests, WebviewCapture};

/// Which client answered a request: the in-process one, or the socket peer
/// with this id ([`PeerHandle::id`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Responder {
    Local,
    Peer(u64),
}

/// See the module docs.
pub struct ClientRouter {
    local: Arc<dyn ClientRequests>,
    local_capture: Arc<dyn WebviewCapture>,
    peers: peers::PeerList,
    next_peer: AtomicU64,
    live_hook: OnceLock<LiveHook>,
}

impl ClientRouter {
    #[must_use]
    pub fn new(local: Arc<dyn ClientRequests>, local_capture: Arc<dyn WebviewCapture>) -> Self {
        Self {
            local,
            local_capture,
            peers: Arc::new(Mutex::new(Vec::new())),
            next_peer: AtomicU64::new(1),
            live_hook: OnceLock::new(),
        }
    }

    /// The in-process client's request seam.
    #[must_use]
    pub fn local(&self) -> &Arc<dyn ClientRequests> {
        &self.local
    }

    /// Whether the in-process client can answer right now.
    #[must_use]
    pub fn local_attached(&self) -> bool {
        self.local.is_attached()
    }

    /// Whether some client can answer a request needing `capability`: the
    /// attached local client (never for [`Capability::Peer`]), or a peer that
    /// announced it.
    #[must_use]
    pub fn has_client_for(&self, capability: Capability) -> bool {
        (capability != Capability::Peer && self.local_attached())
            || self.peers.lock().iter().any(|p| p.has(capability))
    }

    /// [`Self::has_view_client`] on this machine only: the attached local
    /// client or an `app` peer on the local socket, never a network one.
    #[must_use]
    pub fn has_local_view_client(&self) -> bool {
        self.local_attached()
            || self
                .peers
                .lock()
                .iter()
                .any(|p| p.kind() == ClientKind::App && p.on_local_socket())
    }

    /// Whether some client mounts harness views: the attached local client or
    /// an `app` peer. A tray or a CLI never does.
    #[must_use]
    pub fn has_view_client(&self) -> bool {
        self.local_attached()
            || self
                .peers
                .lock()
                .iter()
                .any(|p| p.kind() == ClientKind::App)
    }
}
