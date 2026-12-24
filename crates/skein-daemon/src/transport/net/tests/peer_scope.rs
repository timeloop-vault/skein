//! What a peer connection is refused (#1108): every frame but a `peer`
//! request and a client reply.

use std::sync::Arc;

use serde_json::json;
use skein_proto::wire::{FrameKind, Subscribe};
use skein_proto::{Request, request::RoomsRequest, request::RunnerRequest};

use super::peer_support::{
    OWN, PEER, fast_sweep, own_info, peer_connection, peer_request, pong, rig, round_trip,
};
use super::support::{RemoteLink, start_full};
use super::support_ws::{FrameWs, frame_bytes, request_bytes};
use crate::dispatch::test_support::test_dispatcher;
use crate::event_sink::EventSink;
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

fn attach() -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".to_owned(),
        harness_id: "h".to_owned(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
    })
}

fn flush() -> Request {
    Request::Rooms(RoomsRequest::Flush)
}

fn refused() -> skein_proto::Response {
    Err("peer_scope".to_owned())
}

async fn connected() -> (super::peer_support::Rig, FrameWs) {
    let rig = rig().await;
    let (_, token) = rig.net.mint_peer(OWN, PEER, None);
    let c = peer_connection(&rig.net, &token).await;
    (rig, c)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscribe_is_refused_and_no_event_arrives() {
    let (rig, mut c) = connected().await;
    let subscribe = Subscribe {
        instance_id: rig.net.events.instance_id().to_owned(),
        since: 0,
    };
    let body = serde_json::to_vec(&subscribe).unwrap();
    c.send(frame_bytes(FrameKind::Subscribe, 5, &body)).await;
    assert_eq!(c.response().await, (5, refused()));
    let (end, _) = c.next_frame().await.expect("the channel's end");
    assert_eq!((end.kind, end.channel), (FrameKind::StreamEnd, 5));
    rig.net
        .events
        .emit_json("skein://probe", json!({}).to_string())
        .unwrap();
    // The next frame is the response, not the event.
    round_trip(&mut c, 6).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_opens_a_stream_is_refused_before_the_stream() {
    let (rig, mut c) = connected().await;
    assert!(attach().stream_kind().is_some());
    let calls = rig.net.link.calls();
    c.send(request_bytes(5, &attach())).await;
    assert_eq!(c.response().await, (5, refused()));
    assert_eq!(rig.net.link.calls(), calls);
    // No StreamEnd or item in between.
    round_trip(&mut c, 6).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_outside_the_peer_group_never_reach_the_handler() {
    let (rig, mut c) = connected().await;
    let calls = rig.net.link.calls();
    c.send(request_bytes(2, &flush())).await;
    assert_eq!(c.response().await, (2, refused()));
    let body = serde_json::to_vec(&flush()).unwrap();
    c.send(frame_bytes(FrameKind::RequestNow, 3, &body)).await;
    assert_eq!(c.response().await, (3, refused()));
    assert_eq!(rig.net.link.calls(), calls);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_close_is_ignored_and_a_stray_client_reply_is_allowed() {
    let (_rig, mut c) = connected().await;
    c.send(frame_bytes(FrameKind::StreamClose, 9, &[])).await;
    c.send(frame_bytes(FrameKind::ClientReplyJson, 9, b"null"))
        .await;
    round_trip(&mut c, 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_is_refused_the_peer_group_over_the_network() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = test_dispatcher(dir.path());
    let devices = dispatcher.devices.clone();
    let net = start_full(
        Arc::new(InProcessLink::new(dispatcher)),
        RemoteLink::new(FakeLink::answering(pong())),
        fast_sweep(),
        Some(devices),
        own_info(),
        None,
    )
    .await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    c.send(request_bytes(1, &peer_request())).await;
    assert_eq!(c.response().await, (1, Err("peer_only".to_owned())));
}
