//! The dialer against a real listener (#1109): going live, requests both
//! ways, restarts of either side, pause, resume and unlink.

use std::time::Duration;

use skein_proto::Reply;
use skein_proto::peers::PeerLinkState;
use skein_proto::request::PeerRequest;

use super::peer_dial_support::{A_ID, SideA, SideB, dispatcher_link, linked, now, recorder};
use crate::dispatch::test_support::test_daemon;
use crate::peer_link::store::PEERS_DIR;
use crate::transport::tests::support::within;

const SPAN: Duration = Duration::from_secs(10);

fn pair(change: &str, state: &str) -> (String, String) {
    (change.to_owned(), state.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_link_goes_live_on_both_sides() {
    let (_b, proxy, a, _) = linked().await;
    assert_eq!(a.entry().state, PeerLinkState::Live);
    assert_eq!(
        a.events.changes(),
        [pair("linked", "connecting"), pair("state", "live")]
    );
    assert_eq!(proxy.accepted(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_is_carried_both_ways_to_the_peer_handler() {
    let b = SideB::start().await;
    let dir = tempfile::tempdir().unwrap();
    let daemon = test_daemon(dir.path());
    let id = daemon.identity.daemon_id.clone();
    let a = SideA::over(dir, &id, dispatcher_link(&daemon));
    let token = b.mint(&id, None);
    a.links
        .link(b.link_at(b.addr.port(), &token), now())
        .unwrap();
    a.live().await;
    b.has_peer(&id, true).await;

    // A JSON reply is the peer handler's; `peer_scope` and `peer_only`
    // would mean the request was stopped before it.
    let answer = within(
        "a to b",
        a.links.request(&b.id, PeerRequest::ListRooms {}, SPAN),
    )
    .await;
    assert!(matches!(answer, Ok(Ok(Reply::Json(_)))), "{answer:?}");
    let answer = b
        .daemon
        .clients
        .call_daemon_peer(&id, PeerRequest::ListRooms {}, SPAN)
        .await;
    assert!(matches!(answer, Some(Ok(Ok(Reply::Json(_))))), "{answer:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_dialer_comes_back_live_from_its_files() {
    let (b, proxy, mut a, _) = linked().await;
    let before = b.peer_of(&a.id);
    a.restart();
    a.live().await;
    assert_eq!(a.events.changes()[0], pair("state", "connecting"));
    b.has_peer(&a.id, true).await;
    assert_ne!(b.peer_of(&a.id), before);
    assert_eq!(proxy.accepted(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_listener_is_offline_then_live() {
    let mut b = SideB::start().await;
    let a = SideA::start(A_ID, recorder());
    let token = b.mint(&a.id, None);
    a.links
        .link(b.link_at(b.addr.port(), &token), now())
        .unwrap();
    a.live().await;
    let seen = a.events.changes().len();

    b.stop().await;
    a.reaches(PeerLinkState::Offline, None).await;
    b.listen().await;
    a.live().await;
    assert_eq!(
        a.events.changes()[seen..],
        [pair("state", "offline"), pair("state", "live")]
    );
    b.has_peer(&a.id, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_closes_the_link_and_resume_reconnects() {
    let (b, proxy, mut a, _) = linked().await;
    a.links.set_enabled(&b.id, false, now()).unwrap();
    assert_eq!(a.entry().state, PeerLinkState::Paused);
    b.has_peer(&a.id, false).await;
    proxy.stays_at(1).await;

    a.restart();
    assert_eq!(a.entry().state, PeerLinkState::Paused);
    proxy.stays_at(1).await;

    a.links.set_enabled(&b.id, true, now()).unwrap();
    a.live().await;
    b.has_peer(&a.id, true).await;
    assert_eq!(proxy.accepted(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn unlink_closes_the_connection_and_deletes_the_file() {
    let (b, proxy, a, _) = linked().await;
    let file = a
        .dir
        .path()
        .join(PEERS_DIR)
        .read_dir()
        .unwrap()
        .next()
        .expect("a peer file")
        .unwrap()
        .path();
    a.links.unlink(&b.id).unwrap();
    assert!(!file.exists());
    assert_eq!(a.links.entries().len(), 0);
    b.has_peer(&a.id, false).await;
    proxy.stays_at(1).await;
    assert_eq!(a.events.changes().last(), Some(&pair("unlinked", "")));
}
