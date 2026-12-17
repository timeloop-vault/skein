//! A peer that pings but never reads must not pin a connection (#978).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use skein_proto::request::FsRequest;
use skein_proto::{Reply, Request};
use tokio::io::AsyncWriteExt;

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_http::{eventually, masked_frame, raw_upgrade, read_to_end_lenient};
use super::support_ws::{FrameWs, hello_bytes, request_bytes};
use crate::transport::tests::support::FakeLink;

const SILENCE: Duration = Duration::from_millis(1500);

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_pings_but_never_reads_is_dropped_by_the_write_timeout() {
    let limits = NetLimits {
        ping_interval: Duration::from_millis(100),
        silence_timeout: SILENCE,
        ..NetLimits::default()
    };
    // 4 MiB per answer, far more in total than the socket buffers take.
    let link = RemoteLink::new(FakeLink::answering(Ok(Reply::Bytes(vec![7u8; 4 << 20]))));
    let net = start(link, limits).await;
    let (_, token) = net.pair();
    let tls = raw_upgrade(&net, &token).await;
    let (mut reader, mut writer) = tokio::io::split(tls);
    writer
        .write_all(&masked_frame(2, &hello_bytes()))
        .await
        .unwrap();
    for channel in 1..=16 {
        let read = Request::Fs(FsRequest::ReadFileText { path: "p".into() });
        writer
            .write_all(&masked_frame(2, &request_bytes(channel, &read)))
            .await
            .unwrap();
    }
    // Keep the connection "alive" with pings, and never read.
    let stop = Arc::new(AtomicBool::new(false));
    let pinger = {
        let stop = Arc::clone(&stop);
        tokio::spawn(async move {
            while !stop.load(Ordering::SeqCst) {
                if writer.write_all(&masked_frame(9, b"")).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
    };
    let started = Instant::now();
    eventually("the stalled connection is reported closed", || {
        !net.link.closed.lock().is_empty()
    })
    .await;
    let after = started.elapsed();
    assert!(
        after < SILENCE + Duration::from_secs(6),
        "dropped late: {after:?}"
    );
    stop.store(true, Ordering::SeqCst);
    let _ = pinger.await;
    // The server's side is gone: the client reads what was buffered, then the end.
    read_to_end_lenient(&mut reader).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(net.link.closed.lock().len(), 1, "closed exactly once");
    // The listener serves the next connection.
    let mut c = FrameWs::hello(&net, &token).await;
    c.send(request_bytes(
        1,
        &Request::Fs(FsRequest::ReadFileText { path: "p".into() }),
    ))
    .await;
    assert_eq!(c.response().await.0, 1);
}
