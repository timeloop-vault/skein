//! Shutdown of the network listener (#978): every connection ends, in every
//! stage, within the bound, and nothing connects afterwards.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use skein_proto::Reply;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_http::{eventually, read_to_end_lenient};
use super::support_ws::FrameWs;
use crate::transport::tests::support::{FakeLink, within};

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_ends_a_live_connection_an_idle_pre_auth_one_and_a_half_done_handshake() {
    let link: Arc<RemoteLink> = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!(1)))));
    // Long timeouts: only the shutdown can end the two pre-auth connections.
    let mut net = start(
        link,
        NetLimits {
            tls_handshake_timeout: Duration::from_secs(60),
            http_header_timeout: Duration::from_secs(60),
            ping_interval: Duration::from_secs(60),
            silence_timeout: Duration::from_secs(120),
            ..NetLimits::default()
        },
    )
    .await;
    let (_, token) = net.pair();
    let mut live = FrameWs::hello(&net, &token).await;
    let mut idle = net.tls().await;
    // The start of a TLS record: the handshake is waiting for the rest.
    let mut half = TcpStream::connect(net.addr).await.unwrap();
    half.write_all(&[0x16, 0x03, 0x01, 0x00, 0xf0, 0x01])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(net.link.closed.lock().is_empty());

    let started = Instant::now();
    net.stop();
    within("the serve task returns", &mut net.task)
        .await
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "serve_until took {:?}",
        started.elapsed()
    );

    // All three are over: reads reach their end instead of waiting.
    live.until_end().await;
    assert_eq!(read_to_end_lenient(&mut idle).await.len(), 0);
    assert_eq!(read_to_end_lenient(&mut half).await.len(), 0);
    eventually("the live connection is reported closed", || {
        net.link.closed.lock().len() == 1
    })
    .await;

    // The port is closed.
    assert!(TcpStream::connect(net.addr).await.is_err());
}
