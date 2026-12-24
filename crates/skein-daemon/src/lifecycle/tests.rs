//! The stop signal (#798): who may ask, what the listener hears.

use std::io::Read;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use skein_proto::peers::PeerLinkState;
use skein_proto::request::PeerLink;
use skein_proto::{Request, Response};
use tempfile::TempDir;

use super::Lifecycle;
use crate::dispatch::ClientStream;
use crate::dispatch::test_support::test_daemon;
use crate::transport::DaemonLink;

#[test]
fn a_stop_with_no_listener_is_refused() {
    let lifecycle = Lifecycle::new();
    let err = lifecycle.request_stop("test").unwrap_err();
    assert_eq!(
        err,
        "this daemon is embedded in the app and cannot be stopped by request"
    );
    assert!(!lifecycle.is_stopping());
}

#[tokio::test]
async fn a_stop_resolves_the_listener_with_its_reason() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    assert!(!lifecycle.is_stopping());
    lifecycle.request_stop("because").unwrap();
    assert!(lifecycle.is_stopping());
    let reason = tokio::time::timeout(Duration::from_secs(5), listener.requested())
        .await
        .expect("the listener resolves");
    assert_eq!(reason, "because");
}

#[tokio::test]
async fn a_stop_made_before_the_await_is_not_lost() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    lifecycle.request_stop("early").unwrap();
    // The first await comes after the request; and a second listener, made
    // later still, hears it too.
    assert_eq!(listener.requested().await, "early");
    let mut late = lifecycle.listen();
    assert_eq!(late.requested().await, "early");
}

#[tokio::test]
async fn the_listener_waits_until_asked() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    let waited = tokio::time::timeout(Duration::from_millis(100), listener.requested()).await;
    assert!(waited.is_err(), "nothing was requested");
}

#[tokio::test]
async fn a_dropped_lifecycle_releases_the_listener() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    drop(lifecycle);
    assert_eq!(listener.requested().await, "daemon dropped");
}

/// Receives nothing: the dialed address below never answers.
struct Idle;

impl DaemonLink for Idle {
    fn request(&self, _: Request, _: Option<ClientStream>) -> BoxFuture<'static, Response> {
        unreachable!()
    }

    fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
        unreachable!()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shut_down_daemon_dials_no_link() {
    let data = TempDir::new().unwrap();
    let d = test_daemon(data.path());
    // A plain socket: the dial is seen arriving and is never answered.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let link = |id: &str| PeerLink {
        daemon_id: id.to_owned(),
        address: "127.0.0.1".to_owned(),
        port: listener.local_addr().unwrap().port(),
        key_hash: "ab".repeat(32),
        token: "t".to_owned(),
        label: "box".to_owned(),
    };
    d.peer_links.start(Arc::new(Idle));
    d.peer_links
        .link(link("aaaaaaaa-0000-4000-8000-000000000002"), 1)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut held = loop {
        if let Ok((socket, _)) = listener.accept() {
            break socket;
        }
        assert!(Instant::now() < deadline, "the link was never dialed");
        std::thread::sleep(Duration::from_millis(10));
    };

    d.shutdown();

    // The dial in progress is dropped: its socket ends.
    held.set_nonblocking(false).unwrap();
    held.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut buffer = [0_u8; 4096];
    loop {
        match held.read(&mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset, "{e}");
                break;
            }
        }
    }
    // Neither a new start nor a new link dials.
    d.peer_links.start(Arc::new(Idle));
    d.peer_links
        .link(link("bbbbbbbb-0000-4000-8000-000000000003"), 2)
        .unwrap();
    let added = d.peer_links.entries().pop().unwrap();
    assert_eq!(added.state, PeerLinkState::Offline);
    std::thread::sleep(Duration::from_millis(300));
    assert!(listener.accept().is_err(), "dialed after shutdown");
}
