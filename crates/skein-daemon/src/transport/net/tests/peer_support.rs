//! What the peer connection tests (#1108) share: a listener whose daemon id
//! is a real UUID, with a client router, and a WebSocket that has said a
//! peer's hello.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::PeerRequest;
use skein_proto::wire::{Capability, ClientKind, FrameKind, Hello};
use skein_proto::{Reply, Request, Response};

use super::super::NetLimits;
use super::support::{Net, RemoteLink, start_full};
use super::support_ws::{FrameWs, frame_bytes, request_bytes};
use crate::client_router::ClientRouter;
use crate::client_router::tests::support::{FakeLocal, router};
use crate::transport::HelloInfo;
use crate::transport::tests::support::{FakeLink, info};

/// The listening daemon's id.
pub const OWN: &str = "aaaaaaaa-1111-1111-1111-111111111111";
/// The dialing daemon's id.
pub const PEER: &str = "bbbbbbbb-2222-2222-2222-222222222222";

pub struct Rig {
    pub net: Net,
    pub router: Arc<ClientRouter>,
}

pub fn own_info() -> HelloInfo {
    HelloInfo {
        daemon_id: OWN.to_owned(),
        ..info()
    }
}

pub fn fast_sweep() -> NetLimits {
    NetLimits {
        expiry_sweep_interval: std::time::Duration::from_millis(50),
        ..super::support::no_lockout()
    }
}

/// A listener over a fake link that answers every request with `"pong"`.
pub async fn rig() -> Rig {
    let link = RemoteLink::new(FakeLink::answering(pong()));
    let router = router(&FakeLocal::new(false));
    let net = start_full(
        link.clone(),
        link,
        fast_sweep(),
        None,
        own_info(),
        Some(Arc::clone(&router)),
    )
    .await;
    Rig { net, router }
}

#[allow(clippy::unnecessary_wraps)]
pub fn pong() -> Response {
    Ok(Reply::Json(json!("pong")))
}

impl Rig {
    /// Nothing of a client or a peer daemon is registered.
    pub fn assert_unregistered(&self) {
        assert!(self.router.daemon_peer(PEER).is_none());
        assert!(!self.router.has_client_for(Capability::Peer));
        assert!(!self.router.has_view_client());
    }
}

pub fn peer_request() -> Request {
    Request::Peer(PeerRequest::ListRooms {})
}

pub fn hello_of(kind: ClientKind, capabilities: &[Capability], daemon_id: Option<&str>) -> Vec<u8> {
    let mut hello = Hello::new(kind, capabilities.to_vec());
    hello.daemon_id = daemon_id.map(str::to_owned);
    frame_bytes(FrameKind::Hello, 0, &serde_json::to_vec(&hello).unwrap())
}

pub fn good_hello() -> Vec<u8> {
    hello_of(ClientKind::Daemon, &[Capability::Peer], Some(PEER))
}

/// The reply to the hello `bytes` sent with `token`.
pub async fn say(net: &Net, token: &str, bytes: Vec<u8>) -> (FrameWs, Value) {
    let mut c = FrameWs::connect(net, token).await;
    c.send(bytes).await;
    let (header, payload) = c.next_frame().await.expect("a hello reply");
    assert_eq!(header.kind, FrameKind::HelloReply);
    (c, serde_json::from_slice(&payload).unwrap())
}

/// A peer connection past its hello, and proven registered by a round trip.
pub async fn peer_connection(net: &Net, token: &str) -> FrameWs {
    let (mut c, reply) = say(net, token, good_hello()).await;
    assert_eq!(reply["status"], json!("ok"), "{reply}");
    round_trip(&mut c, 1).await;
    c
}

/// A `peer` request on `channel` whose answer is the fake link's, and is the
/// very next frame.
pub async fn round_trip(c: &mut FrameWs, channel: u32) {
    c.send(request_bytes(channel, &peer_request())).await;
    assert_eq!(c.response().await, (channel, pong()));
}
