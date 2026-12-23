//! A peer daemon's hello is not served yet (#1107): over the local socket it
//! gets no reply, the connection closes and no client is registered.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::RoomsRequest;
use skein_proto::wire::{Capability, ClientKind, FrameKind, Hello};
use skein_proto::{Reply, Request};

use super::support::{
    FakeLink, Served, raw_connect, read_frame, read_response, serve_with_clients, test_endpoint,
    within, write_frame, write_request,
};
use crate::client_router::ClientRouter;
use crate::client_router::tests::support::{FakeLocal, router};

fn rig() -> (Arc<ClientRouter>, Arc<FakeLink>, Served) {
    let router = router(&FakeLocal::new(false));
    let link = FakeLink::answering(Ok(Reply::Json(Value::Null)));
    let server = serve_with_clients(test_endpoint(), link.clone(), Arc::clone(&router));
    (router, link, server)
}

async fn is_closed_unregistered(kind: ClientKind, capabilities: &[Capability]) {
    let (router, link, server) = rig();
    let mut raw = raw_connect(server.endpoint()).await;
    let mut hello = Hello::new(kind, capabilities.to_vec());
    hello.daemon_id = Some("other-daemon".to_owned());
    let body = serde_json::to_vec(&hello).unwrap();
    write_frame(&mut raw, FrameKind::Hello, 0, &body).await;

    let first = within("close", read_frame(&mut raw)).await;
    assert!(first.is_none(), "{kind:?} {capabilities:?} got {first:?}");
    assert!(!router.has_client_for(Capability::Peer));
    assert!(!router.has_client_for(Capability::Design));
    assert!(!router.has_view_client());
    assert!(link.seen.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_hello_is_closed_without_a_reply() {
    is_closed_unregistered(ClientKind::Daemon, &[]).await;
    is_closed_unregistered(ClientKind::Daemon, &[Capability::Design]).await;
    is_closed_unregistered(ClientKind::Daemon, &[Capability::Peer]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_capability_alone_is_closed_without_a_reply() {
    is_closed_unregistered(ClientKind::App, &[Capability::Peer]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_capability_beside_design_is_closed_without_a_reply() {
    is_closed_unregistered(ClientKind::App, &[Capability::Design, Capability::Peer]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hello_with_only_a_daemon_id_connects_as_before() {
    let (router, _link, server) = rig();
    let mut raw = raw_connect(server.endpoint()).await;
    let mut hello = Hello::new(ClientKind::App, vec![Capability::Design]);
    hello.daemon_id = Some("other-daemon".to_owned());
    let body = serde_json::to_vec(&hello).unwrap();
    write_frame(&mut raw, FrameKind::Hello, 0, &body).await;

    let (header, payload) = within("hello reply", read_frame(&mut raw)).await.unwrap();
    assert_eq!(header.kind, FrameKind::HelloReply);
    let reply: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(reply["status"], json!("ok"));
    // A round trip proves the read loop, which registers first, is running.
    write_request(&mut raw, 1, &Request::Rooms(RoomsRequest::Flush)).await;
    assert_eq!(
        read_response(&mut raw).await,
        (1, Ok(Reply::Json(Value::Null)))
    );
    assert!(router.has_client_for(Capability::Design));
    assert!(!router.has_client_for(Capability::Peer));
}
