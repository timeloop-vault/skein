//! Pings and the silence rule (D9, #978).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use skein_proto::request::FsRequest;
use skein_proto::{Reply, Request};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_http::{eventually, masked_frame, raw_upgrade};
use super::support_ws::{FrameWs, hello_bytes, request_bytes};
use crate::transport::tests::support::{FakeLink, within};

const PING: Duration = Duration::from_millis(100);
const SILENCE: Duration = Duration::from_millis(700);

fn limits() -> NetLimits {
    NetLimits {
        ping_interval: PING,
        silence_timeout: SILENCE,
        ..NetLimits::default()
    }
}

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_answers_pings_outlives_the_silence_timeout() {
    let net = start(link(), limits()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    // Reading drives the library's automatic pongs. Three silence timeouts.
    c.read_for(SILENCE * 3).await;
    assert!(
        c.pings >= 10,
        "expected about one ping per {PING:?}, saw {}",
        c.pings
    );
    assert!(net.link.closed.lock().is_empty(), "still connected");
    c.send(request_bytes(1, &read("p"))).await;
    assert_eq!(c.response().await.0, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_goes_silent_after_the_hello_is_dropped_after_the_silence_timeout() {
    let net = start(link(), limits()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    let silent_since = Instant::now();
    // Neither reading nor writing: no pong leaves the client.
    eventually("the silent client is dropped", || {
        !net.link.closed.lock().is_empty()
    })
    .await;
    let waited = silent_since.elapsed();
    assert!(waited >= SILENCE / 2, "dropped too early: {waited:?}");
    assert!(
        waited < SILENCE + Duration::from_secs(5),
        "dropped late: {waited:?}"
    );
    // What the client then finds: pings that went unanswered, and the end.
    c.until_end().await;
    assert_eq!(net.link.closed.lock().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_of_an_unfinished_message_do_not_restart_the_silence_clock() {
    // The caveat of the previous step: the clock restarts on a whole message
    // only, so a message trickled slower than silence_timeout in total is cut
    // off although bytes keep arriving.
    let net = start(link(), limits()).await;
    let (_, token) = net.pair();
    let tls = raw_upgrade(&net, &token).await;
    let (mut reader, mut writer) = tokio::io::split(tls);
    // A complete hello first, so the connection is a client and its end is
    // reported.
    writer
        .write_all(&masked_frame(2, &hello_bytes()))
        .await
        .unwrap();
    let started = Instant::now();
    let reading = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => return Instant::now(),
                Ok(_) => {}
            }
        }
    });
    // A binary message of 2000 bytes, sent one byte at a time.
    let full = masked_frame(2, &[0u8; 2000]);
    for byte in full {
        if reading.is_finished() || writer.write_all(&[byte]).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ended = within("the server drops the trickler", reading)
        .await
        .unwrap();
    let after = ended - started;
    assert!(after >= SILENCE / 2, "dropped too early: {after:?}");
    assert!(
        after < SILENCE + Duration::from_secs(5),
        "dropped late: {after:?}"
    );
    eventually("the connection is reported closed", || {
        !net.link.closed.lock().is_empty()
    })
    .await;
}
