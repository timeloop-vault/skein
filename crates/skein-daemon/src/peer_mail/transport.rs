//! What the mail router needs of the linked daemons: the way to one, over
//! [`PeerRoute`], and whether it is still linked.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use skein_proto::peer::PeerRequest;

use super::{Attempt, PeerDirectory};
use crate::client_router::ClientRouter;
use crate::peer_link::{PeerLinks, PeerRoute};

/// The way to a peer, replaceable in tests.
pub trait PeerMailTransport: Send + Sync {
    /// Whether there is a connection to `daemon_id` to send on.
    fn is_live(&self, daemon_id: &str) -> bool;

    /// Whether `daemon_id` is linked in either direction, live or not.
    /// Blocking.
    ///
    /// # Errors
    /// The db's message, or that the stored links could not all be read.
    fn is_linked(&self, daemon_id: &str) -> Result<bool, String>;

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
    route: PeerRoute,
    directory: PeerDirectory,
}

impl LinkedTransport {
    #[must_use]
    pub fn new(
        links: Arc<PeerLinks>,
        clients: Arc<ClientRouter>,
        directory: PeerDirectory,
    ) -> Self {
        Self {
            route: PeerRoute::new(links, clients),
            directory,
        }
    }
}

impl PeerMailTransport for LinkedTransport {
    fn is_live(&self, daemon_id: &str) -> bool {
        self.route.is_live(daemon_id)
    }

    fn is_linked(&self, daemon_id: &str) -> Result<bool, String> {
        self.directory.is_linked(daemon_id)
    }

    fn deliver(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> BoxFuture<'static, Attempt> {
        let route = self.route.clone();
        let daemon_id = daemon_id.to_owned();
        Box::pin(async move {
            match route.request(&daemon_id, request, timeout).await {
                Ok(response) => Attempt::from_reply(response),
                Err(error) => Attempt::from_link_error(error),
            }
        })
    }
}
