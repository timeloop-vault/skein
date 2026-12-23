//! The frame protocol over the WebSocket (D9, #978): the hello, frames that
//! do not line up with messages, and the end of a connection.

use std::sync::Arc;
use std::time::Duration;

use futures_util::SinkExt;
use serde_json::json;
use skein_proto::request::FsRequest;
use skein_proto::wire::{FrameKind, HelloReply, parse_hello_reply};
use skein_proto::{PROTO_VERSION, Reply, Request};
use tokio_tungstenite::tungstenite::Message;

use super::super::{MAX_WS_MESSAGE, NetLimits};
use super::support::{RemoteLink, start};
use super::support_http::eventually;
use super::support_ws::{FrameWs, future_hello_bytes, request_bytes};
use crate::transport::tests::support::FakeLink;

fn read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

fn pong_link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

/// Echoes the path of a read as bytes.
fn echo_link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::new(|req| {
        let Request::Fs(FsRequest::ReadFileText { path }) = req else {
            return (Duration::ZERO, Err("unexpected".into()));
        };
        (Duration::ZERO, Ok(Reply::Bytes(path.clone().into_bytes())))
    }))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_mismatch_is_refused_over_wss_with_both_versions_and_the_connection_closes() {
    let net = start(pong_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::connect(&net, &token).await;
    c.send(future_hello_bytes()).await;
    let (header, payload) = c.next_frame().await.expect("a reply");
    assert_eq!(header.kind, FrameKind::HelloReply);
    assert_eq!(header.channel, 0);
    let HelloReply::Refused {
        proto_version,
        client_proto_version,
        message,
        ..
    } = parse_hello_reply(&payload).unwrap()
    else {
        panic!("expected a refusal: {}", String::from_utf8_lossy(&payload));
    };
    assert_eq!(proto_version, PROTO_VERSION);
    assert_eq!(client_proto_version, PROTO_VERSION + 1);
    assert!(message.contains(&proto_version.to_string()), "{message}");
    assert!(
        message.contains(&client_proto_version.to_string()),
        "{message}"
    );
    assert!(c.next_frame().await.is_none(), "nothing after the refusal");
    assert_eq!(net.link.calls(), 0);
    c.until_end().await;
    // A refused hello never became a client, so there is nothing to report.
    assert!(net.link.closed.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_larger_than_one_message_round_trips_in_both_directions() {
    let net = start(echo_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    let before = c.binary;
    // Several MiB, past MAX_WS_MESSAGE, so no single message could carry it.
    let path = "x".repeat(MAX_WS_MESSAGE + 2 * 1024 * 1024);
    let frame = request_bytes(7, &read(&path));
    assert!(frame.len() > MAX_WS_MESSAGE);
    let messages = frame.chunks(512 * 1024).count();
    assert!(messages > 1);
    for part in frame.chunks(512 * 1024) {
        c.send(part.to_vec()).await;
    }
    let (channel, response) = c.response().await;
    assert_eq!(channel, 7);
    let Ok(Reply::Bytes(echoed)) = response else {
        panic!("not a bytes reply");
    };
    assert_eq!(echoed.len(), path.len());
    assert!(echoed == path.as_bytes(), "the echoed bytes differ");
    assert!(
        c.binary - before > 1,
        "the response arrived as {} message(s)",
        c.binary - before
    );
    assert_eq!(net.link.inner.seen.lock().len(), 1);
    assert_eq!(
        serde_json::to_value(&net.link.inner.seen.lock()[0]).unwrap(),
        serde_json::to_value(read(&path)).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_frames_in_one_message_and_a_frame_split_inside_its_header_are_both_served() {
    let net = start(echo_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;

    let mut both = request_bytes(1, &read("one"));
    both.extend(request_bytes(2, &read("two")));
    c.send(both).await;
    let mut got = [c.response().await, c.response().await];
    got.sort_by_key(|(channel, _)| *channel);
    assert_eq!(got[0], (1, Ok(Reply::Bytes(b"one".to_vec()))));
    assert_eq!(got[1], (2, Ok(Reply::Bytes(b"two".to_vec()))));

    let frame = request_bytes(3, &read("three"));
    c.send(frame[..4].to_vec()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    c.send(frame[4..].to_vec()).await;
    assert_eq!(c.response().await, (3, Ok(Reply::Bytes(b"three".to_vec()))));

    // One byte per message, the extreme of the same thing.
    for byte in request_bytes(4, &read("four")) {
        c.send(vec![byte]).await;
    }
    assert_eq!(c.response().await, (4, Ok(Reply::Bytes(b"four".to_vec()))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_message_ends_the_connection_with_close_code_1003() {
    let net = start(pong_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    c.ws.send(Message::text("hello?")).await.unwrap();
    assert_eq!(c.until_end().await, Some(1003));
    eventually("close is reported", || net.link.closed.lock().len() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_close_ends_the_connection_cleanly_and_is_reported_once() {
    let net = start(pong_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    c.send(request_bytes(1, &read("p"))).await;
    assert!(c.response().await.1.is_ok());
    c.ws.close(None).await.unwrap();
    c.until_end().await;
    eventually("close is reported", || !net.link.closed.lock().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(net.link.closed.lock().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_above_the_limit_is_refused_and_never_served() {
    let net = start(pong_link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    // A valid request frame that would be served if the message were taken.
    let path = "y".repeat(MAX_WS_MESSAGE + 1024);
    let frame = request_bytes(1, &read(&path));
    assert!(frame.len() > MAX_WS_MESSAGE);
    c.send(frame).await;
    assert!(c.next_frame().await.is_none(), "no response to it");
    c.until_end().await;
    eventually("close is reported", || net.link.closed.lock().len() == 1).await;
    assert_eq!(net.link.calls(), 0);
    // The refusal ended that connection only.
    let mut d = FrameWs::hello(&net, &token).await;
    d.send(request_bytes(1, &read("small"))).await;
    assert!(d.response().await.1.is_ok());
}
