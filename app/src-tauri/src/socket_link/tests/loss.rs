//! A lost connection: every waiter is released at once, none waits out
//! `SYNC_TIMEOUT`.

use std::time::Instant;

use skein_daemon::pty::PtyEvent;

use super::*;
use crate::socket_test_support::wait_until;

const CLOSED: &str = "daemon connection closed";

#[tokio::test]
async fn connection_loss_fails_pending_and_later_requests_and_ends_streams() {
    let mut server = TestServer::start();
    let link = link_to(&server).await;

    // A stream, so its forwarder has something to end.
    let (sink, probe) = recording::<PtyEvent>();
    link.request(ensure_running(), Some(ClientStream::Pty(Box::new(sink))))
        .await
        .unwrap();

    // A request the daemon never answers.
    server.daemon.hang_requests();
    let pending = link.request(read_request(), None);
    wait_until("the daemon to receive it", || {
        server.daemon.calls().len() == 2
    })
    .await;

    server.kill();

    assert_eq!(pending.await, Err(CLOSED.to_owned()));
    assert_eq!(
        link.request(read_request(), None).await,
        Err(CLOSED.to_owned())
    );
    wait_until("the forwarder to end", || probe.is_dropped()).await;

    let started = Instant::now();
    let err = now(&link, read_request(), None).await.unwrap_err();
    assert!(started.elapsed() < SYNC_TIMEOUT / 2, "request_now waited");
    assert_eq!(err, CLOSED);

    let started = Instant::now();
    let err = now(&link, watch_start(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert!(started.elapsed() < SYNC_TIMEOUT / 2, "request_now waited");
    assert_eq!(err, CLOSED);
}
