//! The daemon's calls to a socket client and its replies (#797): the
//! [`PeerSender`] a connection registers with the router, and the handling
//! of the reply frames the read loop receives.

use std::sync::Arc;

use skein_proto::wire::{ClientCall, FrameKind, MAX_FRAME_LEN, decode_client_reply};

use super::outgoing::Outbox;
use crate::client_router::{PeerHandle, PeerSender};

/// Queues a call as a `ClientCall` frame on one connection's outbox.
pub(super) struct ConnectionSender {
    outbox: Arc<Outbox>,
}

impl ConnectionSender {
    pub(super) fn new(outbox: Arc<Outbox>) -> Self {
        Self { outbox }
    }
}

impl PeerSender for ConnectionSender {
    fn send_call(&self, channel: u32, call: &ClientCall) -> Result<(), String> {
        let body = serde_json::to_vec(call).map_err(|e| format!("cannot encode the call: {e}"))?;
        if !u32::try_from(body.len()).is_ok_and(|n| n <= MAX_FRAME_LEN) {
            return Err(format!(
                "call of {} bytes exceeds the {MAX_FRAME_LEN} byte frame limit",
                body.len()
            ));
        }
        self.outbox
            .send_stream(FrameKind::ClientCall, channel, body)
    }
}

/// Hands a reply frame to the router. A reply that does not decode is logged
/// and the call times out; the connection stays. With no registered peer (a
/// server without a router) the frame is ignored.
pub(super) fn handle_reply(
    peer: Option<&PeerHandle>,
    kind: FrameKind,
    channel: u32,
    payload: &[u8],
) {
    let Some(peer) = peer else {
        tracing::warn!(
            channel,
            "client reply on a server with no client router, ignored"
        );
        return;
    };
    match decode_client_reply(kind, payload) {
        Ok(response) => peer.complete(channel, response),
        // A peer daemon's: debug and no detail, so it cannot flood the log or
        // put its own text there.
        Err(_) if peer.is_daemon() => {
            tracing::debug!(channel, "undecodable client reply, ignored");
        }
        Err(e) => tracing::warn!(channel, error = %e, "undecodable client reply, ignored"),
    }
}
