//! The clients connected over the socket, and the calls made of them (#797).
//!
//! A peer is registered with [`ClientRouter::add_peer`] and lives as long as
//! its [`PeerHandle`]. Each call gets a channel id the peer's reply is matched
//! by; dropping the handle fails every call still waiting on that peer at once.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use skein_proto::request::{PeerRequest, Response};
use skein_proto::wire::{Capability, ClientCall, ClientKind};
use tokio::sync::oneshot;

use super::ClientRouter;

/// What a peer's connection offers the router: send one call frame. Must not
/// block; the reply arrives later through [`PeerHandle::complete`].
pub trait PeerSender: Send + Sync {
    /// Queue `call` for the client on `channel` (never 0).
    ///
    /// # Errors
    /// The call could not be queued, for instance because the connection is
    /// closing.
    fn send_call(&self, channel: u32, call: &ClientCall) -> Result<(), String>;
}

/// Why a call to a peer produced no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// The connection went away before or while the call was waiting.
    Disconnected,
    /// No reply within the caller's timeout.
    TimedOut(Duration),
    /// The call could not be queued on the connection.
    Send(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disconnected => f.write_str("the client disconnected"),
            Self::TimedOut(d) => write!(f, "timed out after {d:?}"),
            Self::Send(e) => write!(f, "no webview is listening for agent requests: {e}"),
        }
    }
}

/// Whether a peer daemon's connection has been told to close, as the
/// connection itself knows it. Once true it stays true.
pub type Closing = Arc<dyn Fn() -> bool + Send + Sync>;

/// Told the daemon id of a peer daemon whose connection just became usable,
/// by the router (accepted) and by `PeerLinks` (dialed). It runs under or near
/// locks, on a connection's own task: it must not block or call back in.
pub type LiveHook = Arc<dyn Fn(&str) + Send + Sync>;

type Pending = oneshot::Sender<Result<Response, CallError>>;

#[derive(Default)]
struct PeerState {
    last_channel: u32,
    closed: bool,
    pending: HashMap<u32, Pending>,
}

/// One connected client.
pub struct Peer {
    pub(super) id: u64,
    kind: ClientKind,
    /// Came over the local socket, as the transport knows it (#1210).
    on_local_socket: bool,
    capabilities: Vec<Capability>,
    /// The daemon's id, for a peer daemon's connection only (#1108).
    daemon_id: Option<String>,
    /// A peer daemon's connection only.
    closing: Option<Closing>,
    sender: Arc<dyn PeerSender>,
    state: Mutex<PeerState>,
}

/// The peers in connection order, shared by the router and every handle.
pub(super) type PeerList = Arc<Mutex<Vec<Arc<Peer>>>>;

/// Removes a call's pending entry when the awaiting future ends or is dropped.
///
/// After [`PeerHandle::complete`] already took the entry the removal finds
/// nothing, which is harmless. It could only remove another call's entry if
/// the channel had been reissued meanwhile, and channels are allocated
/// sequentially (skipping those in use) and do not wrap in practice.
struct CallGuard<'a> {
    peer: &'a Peer,
    channel: u32,
}

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        self.peer.state.lock().pending.remove(&self.channel);
    }
}

impl Peer {
    /// The id of this connection, as [`PeerHandle::id`].
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn kind(&self) -> ClientKind {
        self.kind
    }

    pub(crate) fn on_local_socket(&self) -> bool {
        self.on_local_socket
    }

    pub(crate) fn has(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }

    /// How an error names this peer.
    pub(crate) fn label(&self) -> String {
        format!(
            "{} client {}",
            format!("{:?}", self.kind).to_lowercase(),
            self.id
        )
    }

    /// Calls still waiting for a reply.
    #[cfg(test)]
    pub(crate) fn pending_len(&self) -> usize {
        self.state.lock().pending.len()
    }

    /// Told to close, though its handle may not be dropped yet.
    fn is_closing(&self) -> bool {
        self.closing.as_ref().is_some_and(|closing| closing())
    }

    fn register(&self) -> Result<(u32, oneshot::Receiver<Result<Response, CallError>>), CallError> {
        if self.is_closing() {
            return Err(CallError::Disconnected);
        }
        let mut state = self.state.lock();
        if state.closed {
            return Err(CallError::Disconnected);
        }
        let mut channel = state.last_channel;
        loop {
            channel = channel.wrapping_add(1);
            if channel != 0 && !state.pending.contains_key(&channel) {
                break;
            }
        }
        state.last_channel = channel;
        let (tx, rx) = oneshot::channel();
        state.pending.insert(channel, tx);
        Ok((channel, rx))
    }

    /// Send `call` and wait up to `timeout` for the reply. The pending entry
    /// is gone on every exit, including this future being dropped (see
    /// `CallGuard` for why removing it twice is harmless).
    pub(crate) async fn call(
        self: Arc<Self>,
        call: ClientCall,
        timeout: Duration,
    ) -> Result<Response, CallError> {
        let (channel, rx) = self.register()?;
        let _guard = CallGuard {
            peer: &self,
            channel,
        };
        self.sender
            .send_call(channel, &call)
            .map_err(CallError::Send)?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(CallError::Disconnected),
            Err(_) => Err(CallError::TimedOut(timeout)),
        }
    }

    /// Mark the peer gone and fail everything waiting on it.
    fn close(&self) {
        let pending = {
            let mut state = self.state.lock();
            state.closed = true;
            std::mem::take(&mut state.pending)
        };
        for tx in pending.into_values() {
            let _ = tx.send(Err(CallError::Disconnected));
        }
    }
}

/// A registered peer. Dropping it removes the peer from the router and fails
/// its pending calls with "the client disconnected".
pub struct PeerHandle {
    peer: Arc<Peer>,
    list: PeerList,
}

impl PeerHandle {
    /// The id [`super::Responder::Peer`] names this client by.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.peer.id
    }

    /// Whether this is a peer daemon's connection.
    pub(crate) fn is_daemon(&self) -> bool {
        self.peer.daemon_id.is_some()
    }

    /// Deliver the client's reply to the call on `channel`. A channel nothing
    /// waits on (never issued, timed out, cancelled) is logged and ignored.
    pub fn complete(&self, channel: u32, response: Response) {
        let tx = self.peer.state.lock().pending.remove(&channel);
        if let Some(tx) = tx {
            let _ = tx.send(Ok(response));
        } else if self.is_daemon() {
            // Debug, so a peer daemon cannot flood the log.
            tracing::debug!(
                peer = self.peer.id,
                channel,
                "client reply for a call nobody is waiting on"
            );
        } else {
            tracing::warn!(
                peer = self.peer.id,
                channel,
                "client reply for a call nobody is waiting on"
            );
        }
    }
}

impl Drop for PeerHandle {
    fn drop(&mut self) {
        self.list.lock().retain(|p| p.id != self.peer.id);
        self.peer.close();
    }
}

impl ClientRouter {
    /// Register a connected client. It receives calls for the capabilities it
    /// announced, in connection order, until the returned handle is dropped.
    /// `on_local_socket` comes from the transport, never from the hello.
    pub fn add_peer(
        &self,
        kind: ClientKind,
        on_local_socket: bool,
        capabilities: Vec<Capability>,
        sender: Arc<dyn PeerSender>,
    ) -> PeerHandle {
        self.add(kind, on_local_socket, capabilities, None, sender)
    }

    /// Sets the hook of [`Self::add_daemon_peer`]. Only the first call counts.
    pub fn set_live_hook(&self, hook: LiveHook) {
        let _ = self.live_hook.set(hook);
    }

    /// Register the connection of the peer daemon `daemon_id` (#1108): kind
    /// `Daemon`, capability `Peer` and nothing else, so no call for a client
    /// ever reaches it. `closing` answers whether the connection has been
    /// told to close (replaced, revoked, expired): from then on it is neither
    /// found by [`Self::daemon_peer`] nor called.
    pub fn add_daemon_peer(
        &self,
        daemon_id: String,
        sender: Arc<dyn PeerSender>,
        closing: Closing,
    ) -> PeerHandle {
        let told = self.live_hook.get().map(|hook| (hook, daemon_id.clone()));
        let handle = self.add(
            ClientKind::Daemon,
            false,
            vec![Capability::Peer],
            Some((daemon_id, closing)),
            sender,
        );
        // The list lock is released: the peer is found by now.
        if let Some((hook, daemon_id)) = told {
            hook(&daemon_id);
        }
        handle
    }

    /// The connection of the peer daemon `daemon_id`: the newest one that has
    /// not been told to close. `None` means offline, also in the moment
    /// between a replacement and the newer connection's registration.
    #[must_use]
    pub fn daemon_peer(&self, daemon_id: &str) -> Option<Arc<Peer>> {
        self.peers
            .lock()
            .iter()
            .rev()
            .find(|p| p.daemon_id.as_deref() == Some(daemon_id) && !p.is_closing())
            .cloned()
    }

    /// Send `request` to the connection of the peer daemon `daemon_id`, and
    /// to no other client, waiting up to `timeout`. `None`: not connected.
    pub async fn call_daemon_peer(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> Option<Result<Response, CallError>> {
        let peer = self.daemon_peer(daemon_id)?;
        Some(peer.call(ClientCall::Peer { request }, timeout).await)
    }

    fn add(
        &self,
        kind: ClientKind,
        on_local_socket: bool,
        capabilities: Vec<Capability>,
        daemon: Option<(String, Closing)>,
        sender: Arc<dyn PeerSender>,
    ) -> PeerHandle {
        let (daemon_id, closing) = daemon.unzip();
        let peer = Arc::new(Peer {
            id: self
                .next_peer
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            kind,
            on_local_socket,
            capabilities,
            daemon_id,
            closing,
            sender,
            state: Mutex::new(PeerState::default()),
        });
        self.peers.lock().push(Arc::clone(&peer));
        PeerHandle {
            peer,
            list: Arc::clone(&self.peers),
        }
    }

    /// The connected peers that announced `capability`, in connection order.
    pub(crate) fn peers_with(&self, capability: Capability) -> Vec<Arc<Peer>> {
        self.peers
            .lock()
            .iter()
            .filter(|p| p.has(capability))
            .cloned()
            .collect()
    }
}
