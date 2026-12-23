//! A peer daemon's hello over the network listener (#1107): a valid device
//! token does not get it served. The rig has no client router; the local
//! socket tests cover that nothing is registered.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::wire::{Capability, ClientKind, FrameKind, Hello};
use skein_proto::{Reply, Request, request::RoomsRequest};

use super::super::NetLimits;
use super::support::{Net, RemoteLink, start};
use super::support_ws::{FrameWs, frame_bytes, request_bytes};
use crate::transport::tests::support::FakeLink;

async fn net() -> Net {
    let link = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(Value::Null))));
    start(link, NetLimits::default()).await
}

fn hello(kind: ClientKind, capabilities: &[Capability]) -> Vec<u8> {
    let mut hello = Hello::new(kind, capabilities.to_vec());
    hello.daemon_id = Some("other-daemon".to_owned());
    frame_bytes(FrameKind::Hello, 0, &serde_json::to_vec(&hello).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_hello_with_a_valid_token_is_closed_without_a_reply() {
    let net = Arc::new(net().await);
    let (_, token) = net.pair();
    for (kind, capabilities) in [
        (ClientKind::Daemon, vec![]),
        (ClientKind::Daemon, vec![Capability::Peer]),
        (ClientKind::App, vec![Capability::Peer]),
        (ClientKind::App, vec![Capability::Design, Capability::Peer]),
    ] {
        let mut c = FrameWs::connect(&net, &token).await;
        c.send(hello(kind, &capabilities)).await;
        let first = c.next_frame().await;
        assert!(first.is_none(), "{kind:?} {capabilities:?} got {first:?}");
    }
    assert_eq!(net.link.calls(), 0);
    assert!(net.link.closed.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hello_with_only_a_daemon_id_connects_over_wss_as_before() {
    let net = net().await;
    let (_, token) = net.pair();
    let mut c = FrameWs::connect(&net, &token).await;
    c.send(hello(ClientKind::App, &[])).await;
    let (header, payload) = c.next_frame().await.expect("a hello reply");
    assert_eq!(header.kind, FrameKind::HelloReply);
    let reply: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(reply["status"], json!("ok"));
    c.send(request_bytes(1, &Request::Rooms(RoomsRequest::Flush)))
        .await;
    assert_eq!(c.response().await, (1, Ok(Reply::Json(Value::Null))));
}
