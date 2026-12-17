//! The pre-authentication limits (D10, #978): handshake and header timeouts
//! and the cap on connections that have not shown a token.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use skein_proto::Reply;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_http::{read_to_end_lenient, upgrade_head};
use super::support_ws::{FrameWs, try_ws};
use crate::transport::tests::support::{FakeLink, within};

const SHORT: Duration = Duration::from_millis(400);
const GENEROUS: Duration = Duration::from_secs(5);

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn assert_between(what: &str, took: Duration, low: Duration, high: Duration) {
    assert!(took >= low, "{what}: ended too early, after {took:?}");
    assert!(took < high, "{what}: ended too late, after {took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tcp_connection_that_sends_nothing_is_closed_after_the_handshake_timeout() {
    let net = start(
        link(),
        NetLimits {
            tls_handshake_timeout: SHORT,
            http_header_timeout: Duration::from_secs(30),
            ..NetLimits::default()
        },
    )
    .await;
    let mut tcp = TcpStream::connect(net.addr).await.unwrap();
    let started = Instant::now();
    let rest = read_to_end_lenient(&mut tcp).await;
    assert_eq!(rest.len(), 0);
    assert_between("handshake", started.elapsed(), SHORT * 3 / 4, GENEROUS);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tls_connection_that_sends_no_request_is_closed_after_the_header_timeout() {
    let net = start(
        link(),
        NetLimits {
            http_header_timeout: SHORT,
            ..NetLimits::default()
        },
    )
    .await;
    let mut tls = net.tls().await;
    let started = Instant::now();
    let rest = read_to_end_lenient(&mut tls).await;
    assert!(rest.is_empty(), "no HTTP answer: {rest:?}");
    assert_between("header", started.elapsed(), SHORT * 3 / 4, GENEROUS);
    assert_eq!(net.link.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_head_trickled_one_byte_at_a_time_is_cut_off_at_the_header_timeout() {
    let net = start(
        link(),
        NetLimits {
            http_header_timeout: SHORT,
            ..NetLimits::default()
        },
    )
    .await;
    let (_, token) = net.pair();
    // A head that WOULD upgrade, if it arrived in time.
    let head = upgrade_head("GET", "/ws", Some(&format!("Bearer {token}")));
    let tls = net.tls().await;
    let (mut reader, mut writer) = tokio::io::split(tls);
    let started = Instant::now();
    let reading = tokio::spawn(async move { read_to_end_lenient(&mut reader).await });
    for byte in head.bytes() {
        if reading.is_finished() || writer.write_all(&[byte]).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let received = within("the server ends it", reading).await.unwrap();
    // 30 ms a byte over a head of ~200 bytes is seconds: far past the limit.
    assert_between("trickle", started.elapsed(), SHORT * 3 / 4, GENEROUS);
    assert!(
        !String::from_utf8_lossy(&received).contains("101"),
        "upgraded: {received:?}"
    );
    assert_eq!(net.link.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_over_the_unauthenticated_cap_is_closed_at_once_and_a_freed_place_is_reused() {
    let net = start(
        link(),
        NetLimits {
            max_unauthenticated: 2,
            tls_handshake_timeout: Duration::from_secs(30),
            http_header_timeout: Duration::from_secs(30),
            ..NetLimits::default()
        },
    )
    .await;
    let (_, token) = net.pair();
    let first = TcpStream::connect(net.addr).await.unwrap();
    let second = TcpStream::connect(net.addr).await.unwrap();
    // Let the accept loop see both before the third arrives.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut third = TcpStream::connect(net.addr).await.unwrap();
    let started = Instant::now();
    let rest = read_to_end_lenient(&mut third).await;
    assert_eq!(rest.len(), 0);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "closed at once, not by a timeout: {:?}",
        started.elapsed()
    );

    // One of the two ends; its place frees as soon as the server notices.
    drop(first);
    let mut ws = within("a new connection is accepted", async {
        loop {
            if let Ok(ws) = try_ws(&net, &token).await {
                return ws;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    ws.close(None).await.unwrap();
    drop(second);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authenticated_connection_does_not_count_against_the_cap() {
    let net = start(
        link(),
        NetLimits {
            max_unauthenticated: 1,
            ..NetLimits::default()
        },
    )
    .await;
    let (_, token) = net.pair();
    let mut a = FrameWs::hello(&net, &token).await;
    // The only place is free again: a second client gets in, and a third.
    let b = FrameWs::hello(&net, &token).await;
    let c = FrameWs::hello(&net, &token).await;
    // And the first still works.
    a.send(super::support_ws::request_bytes(
        1,
        &skein_proto::Request::Fs(skein_proto::request::FsRequest::ReadFileText {
            path: "p".into(),
        }),
    ))
    .await;
    assert_eq!(a.response().await.0, 1);
    drop((b, c));
}
