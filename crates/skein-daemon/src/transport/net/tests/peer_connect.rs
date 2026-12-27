//! A peer credential's connection (#1108): the hello it must send, what gets
//! registered and the origin its requests carry.

use std::sync::Arc;

use serde_json::json;
use skein_proto::PROTO_VERSION;
use skein_proto::Reply;
use skein_proto::wire::{Capability, ClientKind};

use super::peer_support::{
    OWN, PEER, good_hello, hello_of, own_info, peer_connection, peer_request, rig, say,
};
use super::support::{RemoteLink, start_full};
use super::support_http::eventually;
use super::support_ws::request_bytes;
use crate::dispatch::{ConnectionOrigin, test_support::test_dispatcher};
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_hello_is_answered_with_our_daemon_id_and_registers_a_daemon() {
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let (mut c, reply) = say(&rig.net, &token, good_hello()).await;
    assert_eq!(reply["status"], json!("ok"));
    assert_eq!(reply["daemonId"], json!(OWN));
    super::peer_support::round_trip(&mut c, 1).await;

    assert!(rig.net.devices.is_peer_connected(&credential));
    assert!(rig.router.daemon_peer(PEER).is_some());
    // No client call ever goes to a peer daemon.
    assert!(rig.router.has_client_for(Capability::Peer));
    for capability in [
        Capability::Design,
        Capability::Capture,
        Capability::FilesDirty,
    ] {
        assert!(!rig.router.has_client_for(capability), "{capability:?}");
    }
    assert!(!rig.router.has_view_client());

    let contexts = rig.net.link.contexts.lock().clone();
    assert_eq!(contexts.len(), 1);
    assert_eq!(
        contexts[0].origin,
        ConnectionOrigin::Peer {
            peer_daemon_id: PEER.to_owned(),
            credential_id: Some(credential.clone()),
        }
    );

    c.ws.close(None).await.unwrap();
    c.until_end().await;
    eventually("unregistered", || {
        rig.router.daemon_peer(PEER).is_none() && !rig.net.devices.is_peer_connected(&credential)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_daemon_id_is_compared_as_a_uuid() {
    let rig = rig().await;
    let (_, token) = rig.net.mint_peer(OWN, PEER, None);
    let upper = PEER.to_uppercase();
    let bytes = hello_of(ClientKind::Daemon, &[Capability::Peer], Some(&upper));
    let (_c, reply) = say(&rig.net, &token, bytes).await;
    assert_eq!(reply["status"], json!("ok"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_request_reaches_the_real_dispatcher() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = test_dispatcher(dir.path());
    let devices = dispatcher.devices.clone();
    let placeholder = RemoteLink::new(FakeLink::answering(super::peer_support::pong()));
    let net = start_full(
        Arc::new(InProcessLink::new(dispatcher)),
        placeholder,
        super::peer_support::fast_sweep(),
        Some(devices),
        own_info(),
        None,
    )
    .await;
    let (_, token) = net.mint_peer(OWN, PEER, None);
    let (mut c, reply) = say(&net, &token, good_hello()).await;
    assert_eq!(reply["status"], json!("ok"));
    c.send(request_bytes(1, &peer_request())).await;
    let (id, answer) = c.response().await;
    assert!(matches!(answer, Ok(Reply::Json(_))), "{answer:?}");
    assert_eq!(id, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_hello_is_refused_with_its_code_and_nothing_is_served() {
    use Capability::{Design, FilesDirty, Peer};
    use ClientKind::{App, Cli, Daemon, Tray};
    let rig = rig().await;
    let (_, token) = rig.net.mint_peer(OWN, PEER, None);
    let other = "cccccccc-3333-3333-3333-333333333333";
    let cases: [(ClientKind, &[Capability], Option<&str>, &str); 11] = [
        (App, &[Peer], Some(PEER), "peer_scope"),
        (App, &[], Some(PEER), "peer_scope"),
        (Tray, &[Peer], Some(PEER), "peer_scope"),
        (Cli, &[], Some(PEER), "peer_scope"),
        (Daemon, &[], Some(PEER), "peer_scope"),
        (Daemon, &[Peer, Design], Some(PEER), "peer_scope"),
        (Daemon, &[FilesDirty], Some(PEER), "peer_scope"),
        (Daemon, &[Peer], None, "wrong_daemon"),
        (Daemon, &[Peer], Some(other), "wrong_daemon"),
        (Daemon, &[Peer], Some("not-a-uuid"), "wrong_daemon"),
        (Daemon, &[Peer], Some(OWN), "self_link"),
    ];
    for (kind, capabilities, daemon_id, code) in cases {
        let bytes = hello_of(kind, capabilities, daemon_id);
        let (mut c, reply) = say(&rig.net, &token, bytes).await;
        let case = format!("{kind:?} {capabilities:?} {daemon_id:?}");
        assert_eq!(reply["status"], json!("refused"), "{case}");
        assert_eq!(reply["code"], json!(code), "{case}");
        assert_eq!(reply["protoVersion"], json!(PROTO_VERSION), "{case}");
        assert_eq!(reply["clientProtoVersion"], json!(PROTO_VERSION), "{case}");
        assert!(!reply["message"].as_str().unwrap().is_empty(), "{case}");
        c.send(request_bytes(1, &peer_request())).await;
        assert!(c.next_frame().await.is_none(), "{case}");
        rig.assert_unregistered();
    }
    assert_eq!(rig.net.link.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_protocol_version_is_refused_first_and_with_no_code() {
    let rig = rig().await;
    let (_, token) = rig.net.mint_peer(OWN, PEER, None);
    let (_c, reply) = say(&rig.net, &token, super::support_ws::future_hello_bytes()).await;
    assert_eq!(reply["status"], json!("refused"));
    assert!(reply.get("code").is_none(), "{reply}");
    rig.assert_unregistered();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_connection_past_the_hello_is_not_counted_as_a_device() {
    let rig = rig().await;
    let (device, _) = rig.net.pair();
    let (_, token) = rig.net.mint_peer(OWN, PEER, Some(&device));
    let _c = peer_connection(&rig.net, &token).await;
    assert_eq!(rig.net.devices.connection_count(&device), 0);
}
