//! Carries one request to a linked daemon. Both ends may link each other, so
//! there may be a connection this daemon dialed, one it accepted, or both:
//! the dialed one is used while it is live.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use skein_proto::peer::PeerRequest;

use super::Attempt;
use crate::client_router::ClientRouter;
use crate::peer_link::{PeerCallError, PeerLinks};

/// The way to a peer, replaceable in tests.
pub trait PeerMailTransport: Send + Sync {
    /// Whether there is a connection to `daemon_id` to send on.
    fn is_live(&self, daemon_id: &str) -> bool;

    /// Sends `request` once, waiting up to `timeout` for the answer.
    fn deliver(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> BoxFuture<'static, Attempt>;
}

/// The transport over the real links.
pub struct LinkedTransport {
    links: Arc<PeerLinks>,
    clients: Arc<ClientRouter>,
}

impl LinkedTransport {
    #[must_use]
    pub fn new(links: Arc<PeerLinks>, clients: Arc<ClientRouter>) -> Self {
        Self { links, clients }
    }
}

impl PeerMailTransport for LinkedTransport {
    fn is_live(&self, daemon_id: &str) -> bool {
        self.links.is_live(daemon_id) || self.clients.daemon_peer(daemon_id).is_some()
    }

    fn deliver(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> BoxFuture<'static, Attempt> {
        let links = Arc::clone(&self.links);
        let clients = Arc::clone(&self.clients);
        let daemon_id = daemon_id.to_owned();
        Box::pin(async move {
            // Every error but `OutcomeUnknown` means nothing was sent, so the
            // accepted connection may still carry it.
            match links.request(&daemon_id, request.clone(), timeout).await {
                Ok(response) => Attempt::from_reply(response),
                Err(e @ PeerCallError::OutcomeUnknown) => Attempt::from_link_error(e),
                Err(e) => match clients.call_daemon_peer(&daemon_id, request, timeout).await {
                    None if e == PeerCallError::Incompatible => Attempt::from_link_error(e),
                    outcome => Attempt::from_call(outcome),
                },
            }
        })
    }
}
