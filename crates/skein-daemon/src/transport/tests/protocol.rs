//! Protocol errors close only the offending connection (#795).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use skein_proto::request::FsRequest;
use skein_proto::wire::{FrameKind, MAX_FRAME_LEN, MAX_HELLO_LEN};
use skein_proto::{Reply, Request};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::support::{
    FakeLink, Raw, connect, expect_closed, raw_connect, raw_handshake, read_response, serve,
    shared, within, write_frame, write_raw_frame, write_request,
};
use crate::dispatch::ConnectionOrigin;
use crate::transport::connection::serve_connection;

fn ping() -> Request {
    Request::Fs(FsRequest::ReadFileText { path: "p".into() })
}

/// Runs `misbehave` on a handshaken raw connection while a good client is
/// connected, then checks the raw one is closed and the good one works.
async fn closes_only_the_offender<F>(misbehave: F)
where
    F: AsyncFnOnce(&mut Raw),
{
    let s = serve(FakeLink::answering(Ok(Reply::Json(json!("pong")))));
    let good = connect(s.endpoint()).await;
    assert_eq!(
        within("warm up", good.request(ping())).await,
        Ok(Reply::Json(json!("pong")))
    );

    let mut bad = raw_connect(s.endpoint()).await;
    raw_handshake(&mut bad).await;
    misbehave(&mut bad).await;
    expect_closed(&mut bad).await;

    assert_eq!(
        within("good client", good.request(ping())).await,
        Ok(Reply::Json(json!("pong")))
    );
    let fresh = connect(s.endpoint()).await;
    assert!(within("fresh client", fresh.request(ping())).await.is_ok());
}

#[tokio::test]
async fn a_frame_that_is_not_a_request_after_hello_closes_that_connection() {
    closes_only_the_offender(async |raw| {
        // A second hello.
        write_frame(raw, FrameKind::Hello, 0, b"{\"protoVersion\":5}").await;
    })
    .await;
    closes_only_the_offender(async |raw| {
        // A response kind, which only the daemon sends.
        write_frame(raw, FrameKind::ResponseJson, 3, b"{\"ok\":1}").await;
    })
    .await;
}

#[tokio::test]
async fn a_request_on_channel_zero_closes_that_connection() {
    closes_only_the_offender(async |raw| {
        write_request(raw, 0, &ping()).await;
    })
    .await;
}

#[tokio::test]
async fn an_unknown_frame_kind_closes_that_connection() {
    closes_only_the_offender(async |raw| {
        write_raw_frame(raw, 0x7f, 1, 2, b"{}").await;
    })
    .await;
    closes_only_the_offender(async |raw| {
        // Not a frame kind at all.
        write_raw_frame(raw, 0x40, 1, 0, b"").await;
    })
    .await;
}

#[tokio::test]
async fn an_over_long_length_closes_that_connection_without_waiting_for_the_payload() {
    closes_only_the_offender(async |raw| {
        // No payload follows: the header alone must be refused.
        write_raw_frame(raw, FrameKind::Request as u8, 1, MAX_FRAME_LEN + 1, b"").await;
    })
    .await;
    closes_only_the_offender(async |raw| {
        write_raw_frame(raw, FrameKind::Request as u8, 1, u32::MAX, b"").await;
    })
    .await;
}

#[tokio::test]
async fn a_client_that_vanishes_mid_frame_ends_only_its_own_connection() {
    let s = serve(FakeLink::answering(Ok(Reply::Json(json!("pong")))));
    let good = connect(s.endpoint()).await;
    let mut bad = raw_connect(s.endpoint()).await;
    raw_handshake(&mut bad).await;
    // A header promising 100 bytes, 1 byte of payload, then gone. (A named
    // pipe has no half-close, so dropping is the only way to say "gone".)
    write_raw_frame(&mut bad, FrameKind::Request as u8, 1, 100, b"{").await;
    drop(bad);
    assert_eq!(
        within("good client", good.request(ping())).await,
        Ok(Reply::Json(json!("pong")))
    );
}

#[tokio::test]
async fn a_first_frame_that_is_not_a_hello_or_has_no_version_closes_that_connection() {
    let s = serve(FakeLink::answering(Ok(Reply::Json(Value::Null))));
    for (kind, body) in [
        (FrameKind::Request as u8, &b"{}"[..]),
        (FrameKind::Hello as u8, &b"not json"[..]),
        (FrameKind::Hello as u8, &b"{\"clientKind\":\"app\"}"[..]),
    ] {
        let mut raw = raw_connect(s.endpoint()).await;
        write_raw_frame(&mut raw, kind, 0, u32::try_from(body.len()).unwrap(), body).await;
        expect_closed(&mut raw).await;
    }
    // A hello that names the right version but is not a hello.
    let mut raw = raw_connect(s.endpoint()).await;
    let body = format!(
        r#"{{"protoVersion":{},"clientKind":"toaster"}}"#,
        skein_proto::PROTO_VERSION
    );
    let body = body.as_bytes();
    write_raw_frame(
        &mut raw,
        FrameKind::Hello as u8,
        0,
        u32::try_from(body.len()).unwrap(),
        body,
    )
    .await;
    expect_closed(&mut raw).await;

    // An over-long hello.
    let mut raw = raw_connect(s.endpoint()).await;
    write_raw_frame(&mut raw, FrameKind::Hello as u8, 0, MAX_HELLO_LEN + 1, b"").await;
    expect_closed(&mut raw).await;

    assert!(connect(s.endpoint()).await.request(ping()).await.is_ok());
}

#[tokio::test]
async fn bad_json_in_a_request_frame_answers_an_error_on_its_channel_and_the_connection_stays() {
    let s = serve(FakeLink::answering(Ok(Reply::Json(json!("pong")))));
    let mut raw = raw_connect(s.endpoint()).await;
    raw_handshake(&mut raw).await;

    write_frame(&mut raw, FrameKind::Request, 7, br#"{"group":"nope"}"#).await;
    let (channel, response) = read_response(&mut raw).await;
    assert_eq!(channel, 7);
    assert!(response.unwrap_err().contains("malformed request"));

    write_frame(&mut raw, FrameKind::Request, 8, b"\xff\xfe").await;
    let (channel, response) = read_response(&mut raw).await;
    assert_eq!(channel, 8);
    assert!(response.is_err());

    write_request(&mut raw, 9, &ping()).await;
    let (channel, response) = read_response(&mut raw).await;
    assert_eq!(channel, 9);
    assert_eq!(response, Ok(Reply::Json(json!("pong"))));
}

#[tokio::test]
async fn a_raw_client_can_pipeline_requests_and_read_the_answers_by_channel() {
    let s = serve(FakeLink::new(|req| {
        let Request::Fs(FsRequest::ReadFileText { path }) = req else {
            return (Duration::ZERO, Err("unexpected".into()));
        };
        let delay = if path == "slow" { 150 } else { 0 };
        (Duration::from_millis(delay), Ok(Reply::Json(json!(path))))
    }));
    let mut raw = raw_connect(s.endpoint()).await;
    raw_handshake(&mut raw).await;
    let ask = |p: &str| Request::Fs(FsRequest::ReadFileText { path: p.into() });
    write_request(&mut raw, 41, &ask("slow")).await;
    write_request(&mut raw, 42, &ask("fast")).await;
    // The fast one overtakes the slow one.
    assert_eq!(
        read_response(&mut raw).await,
        (42, Ok(Reply::Json(json!("fast"))))
    );
    assert_eq!(
        read_response(&mut raw).await,
        (41, Ok(Reply::Json(json!("slow"))))
    );
}

/// The hello timeout is a constant of the connection. Instead of waiting out
/// five real seconds the test serves an in-memory duplex stream with tokio's
/// clock paused: the timer fires as soon as every task is idle.
#[tokio::test(start_paused = true)]
async fn a_client_that_sends_no_hello_is_closed_after_the_hello_timeout() {
    let (mut client, server) = tokio::io::duplex(1024);
    let handler: Arc<dyn crate::transport::DaemonLink> =
        FakeLink::answering(Ok(Reply::Json(Value::Null)));
    let task = tokio::spawn(serve_connection(
        server,
        shared(handler),
        ConnectionOrigin::Local,
    ));

    let started = tokio::time::Instant::now();
    let mut rest = Vec::new();
    let n = tokio::time::timeout(Duration::from_secs(30), client.read_to_end(&mut rest))
        .await
        .expect("the server closed within the (virtual) timeout")
        .unwrap();
    assert_eq!(n, 0);
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_secs(4) && waited <= Duration::from_secs(6),
        "closed after {waited:?}"
    );
    task.await.unwrap();
    // Only the first frame was ever needed: a partial header never finishes it.
    let (mut client, server) = tokio::io::duplex(1024);
    let handler: Arc<dyn crate::transport::DaemonLink> =
        FakeLink::answering(Ok(Reply::Json(Value::Null)));
    let task = tokio::spawn(serve_connection(
        server,
        shared(handler),
        ConnectionOrigin::Local,
    ));
    client.write_all(&[0x01, 0, 0]).await.unwrap();
    let mut rest = Vec::new();
    client.read_to_end(&mut rest).await.unwrap();
    assert_eq!(rest.len(), 0);
    task.await.unwrap();
}

/// A handler that never answers.
struct NeverLink;

impl crate::transport::DaemonLink for NeverLink {
    fn request(
        &self,
        _request: Request,
        _stream: Option<crate::dispatch::ClientStream>,
    ) -> futures_util::future::BoxFuture<'static, skein_proto::Response> {
        Box::pin(std::future::pending())
    }

    fn request_now(
        &self,
        _request: Request,
        _stream: Option<crate::dispatch::ClientStream>,
    ) -> skein_proto::Response {
        Err("not used".to_owned())
    }
}

/// A client that half-closes while a handler never answers does not hold the
/// connection task for ever: the drain gives up after `DRAIN_TIMEOUT` (30 s,
/// virtual here, the clock being paused).
#[tokio::test(start_paused = true)]
async fn a_half_closed_client_with_a_never_answered_request_is_dropped_after_the_drain_timeout() {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let task = tokio::spawn(serve_connection(
        server,
        shared(Arc::new(NeverLink)),
        ConnectionOrigin::Local,
    ));

    let frame = |kind: FrameKind, channel: u32, body: &[u8]| {
        let mut buf = vec![kind as u8];
        buf.extend_from_slice(&channel.to_be_bytes());
        buf.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
        buf.extend_from_slice(body);
        buf
    };
    let hello = serde_json::to_vec(&super::support::app_hello()).unwrap();
    client
        .write_all(&frame(FrameKind::Hello, 0, &hello))
        .await
        .unwrap();
    let mut head = [0u8; skein_proto::wire::HEADER_LEN];
    client.read_exact(&mut head).await.unwrap();
    let len = skein_proto::wire::FrameHeader::decode(&head).unwrap().len;
    let mut reply = vec![0u8; len as usize];
    client.read_exact(&mut reply).await.unwrap();

    let body = serde_json::to_vec(&ping()).unwrap();
    client
        .write_all(&frame(FrameKind::Request, 1, &body))
        .await
        .unwrap();
    client.shutdown().await.unwrap();

    let started = tokio::time::Instant::now();
    tokio::time::timeout(Duration::from_secs(60), task)
        .await
        .expect("serve_connection returned")
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(29));
}
