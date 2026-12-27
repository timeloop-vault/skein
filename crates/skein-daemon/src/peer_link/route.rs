//! The one way to ask something of a linked daemon (#1111, #1113). Both ends
//! may link each other, so there may be a connection this daemon dialed, one
//! it accepted, or both: the dialed one is used while it is live.

use std::sync::Arc;
use std::time::Duration;

use skein_proto::Response;
use skein_proto::peer::PeerRequest;

use super::{PeerCallError, PeerLinks};
use crate::client_router::ClientRouter;

/// Both ways to a peer. Cheap to clone.
#[derive(Clone)]
pub struct PeerRoute {
    links: Arc<PeerLinks>,
    clients: Arc<ClientRouter>,
}

impl PeerRoute {
    #[must_use]
    pub fn new(links: Arc<PeerLinks>, clients: Arc<ClientRouter>) -> Self {
        Self { links, clients }
    }

    /// Whether there is a connection to `daemon_id` to send on.
    #[must_use]
    pub fn is_live(&self, daemon_id: &str) -> bool {
        self.links.is_live(daemon_id) || self.clients.daemon_peer(daemon_id).is_some()
    }

    /// Sends `request` once, waiting up to `timeout` for the answer.
    ///
    /// # Errors
    /// See [`PeerCallError`]; with no connection either way, `Incompatible`
    /// when the dialed link is, else `Offline`. The other daemon's own refusal
    /// is `Ok(Err(_))`.
    pub async fn request(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> Result<Response, PeerCallError> {
        // Every error but `OutcomeUnknown` means nothing was sent, so the
        // accepted connection may still carry it.
        let dialed = self
            .links
            .request(daemon_id, request.clone(), timeout)
            .await;
        let error = match dialed {
            Ok(response) => return Ok(response),
            Err(PeerCallError::OutcomeUnknown) => return Err(PeerCallError::OutcomeUnknown),
            Err(error) => error,
        };
        match self
            .clients
            .call_daemon_peer(daemon_id, request, timeout)
            .await
        {
            Some(outcome) => outcome.map_err(|_| PeerCallError::OutcomeUnknown),
            None if error == PeerCallError::Incompatible => Err(error),
            None => Err(PeerCallError::Offline),
        }
    }
}
