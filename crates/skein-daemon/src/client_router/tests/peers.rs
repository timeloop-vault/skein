//! Calls to a peer: channels, timeouts, cleanup.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use skein_proto::request::{PeerRequest, Reply};
use skein_proto::wire::{Capability, ClientCall, ClientKind};

use super::support::{FakeLocal, FakePeer, peer, router};
use crate::client_router::{CallError, ClientRouter, Closing, first_success};
use crate::db::test_support::fresh_db;
use crate::devices::{Devices, PeerConnectionGuard};

const D: [Capability; 1] = [Capability::Design];
const T: Duration = Duration::from_secs(5);

#[tokio::test(start_paused = true)]
async fn a_peer_that_never_replies_times_out_and_leaks_nothing() {
    let r = router(&FakeLocal::new(false));
    let (_p, _h) = peer(&r, ClientKind::App, &D);
    let legs = r.peer_legs(
        Capability::Design,
        "design.state",
        &json!({}),
        Duration::from_secs(5),
    );
    let err = first_success(legs).await.unwrap_err();
    assert!(err.contains("timed out after"), "{err}");
    assert_eq!(r.peers_with(Capability::Design)[0].pending_len(), 0);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_waiting_future_removes_the_pending_call() {
    let r = router(&FakeLocal::new(false));
    let (p, h) = peer(&r, ClientKind::App, &D);
    let legs = r.peer_legs(
        Capability::Design,
        "design.state",
        &json!({}),
        Duration::from_secs(60),
    );
    let waited = tokio::time::timeout(Duration::from_secs(1), first_success(legs)).await;
    assert!(waited.is_err(), "nobody answered");
    let peers = r.peers_with(Capability::Design);
    assert_eq!(peers[0].pending_len(), 0);
    // A late reply for the cancelled call is ignored, not an error.
    h.complete(p.sent.lock()[0].0, Ok(Reply::Json(json!(1))));
}

#[tokio::test(start_paused = true)]
async fn dropping_the_handle_fails_every_pending_call_at_once() {
    let r = router(&FakeLocal::new(false));
    let (p, h) = peer(&r, ClientKind::App, &D);
    let call = |k: &str| {
        let legs = r.peer_legs(Capability::Design, k, &json!({}), Duration::from_secs(60));
        first_success(legs)
    };
    let (e1, e2, ()) = tokio::join!(call("design.a"), call("design.b"), async {
        while p.calls() < 2 {
            tokio::task::yield_now().await;
        }
        drop(h);
    });
    assert!(e1.unwrap_err().contains("client disconnected"));
    assert!(e2.unwrap_err().contains("client disconnected"));
}

#[tokio::test(start_paused = true)]
async fn concurrent_calls_get_distinct_non_zero_channels() {
    let routed = router(&FakeLocal::new(false));
    let (p, h) = peer(&routed, ClientKind::App, &D);
    let call = |k: &str| {
        first_success(routed.peer_legs(Capability::Design, k, &json!({}), Duration::from_secs(60)))
    };
    let (first, second, ()) = tokio::join!(call("design.a"), call("design.b"), async {
        p.answer(&h, 0, Ok(Reply::Json(json!("x")))).await;
        p.answer(&h, 1, Ok(Reply::Json(json!("y")))).await;
    });
    assert_eq!((first.unwrap(), second.unwrap()), (json!("x"), json!("y")));
    let sent = p.sent.lock();
    assert!(sent[0].0 != 0 && sent[1].0 != 0 && sent[0].0 != sent[1].0);
}

#[tokio::test]
async fn a_connection_that_refuses_the_call_is_not_listening() {
    let r = router(&FakeLocal::new(false));
    let (p, _h) = peer(&r, ClientKind::App, &D);
    p.refuse.store(true, Ordering::SeqCst);
    let legs = r.peer_legs(
        Capability::Design,
        "design.state",
        &json!({}),
        Duration::from_secs(5),
    );
    let err = first_success(legs).await.unwrap_err();
    assert!(err.contains("no webview is listening"), "{err}");
    assert_eq!(r.peers_with(Capability::Design)[0].pending_len(), 0);
}

#[test]
fn a_reply_on_an_unknown_channel_is_ignored() {
    let r = router(&FakeLocal::new(false));
    let (_p, h) = peer(&r, ClientKind::App, &D);
    h.complete(99, Ok(Reply::Json(json!(null))));
}

#[test]
fn a_daemon_peer_gets_no_client_call_and_the_newest_one_is_found() {
    let r = crate::client_router::tests::support::router(
        &crate::client_router::tests::support::FakeLocal::new(false),
    );
    let sender = || std::sync::Arc::new(crate::client_router::tests::support::FakePeer::default());
    let open: crate::client_router::Closing = std::sync::Arc::new(|| false);
    let older = r.add_daemon_peer("d1".to_owned(), sender(), open.clone());
    let newer = r.add_daemon_peer("d1".to_owned(), sender(), open);
    for capability in [
        skein_proto::wire::Capability::Design,
        skein_proto::wire::Capability::Capture,
        skein_proto::wire::Capability::FilesDirty,
    ] {
        assert!(!r.has_client_for(capability), "{capability:?}");
        let legs = r.peer_legs(
            capability,
            "kind",
            &serde_json::Value::Null,
            std::time::Duration::from_secs(1),
        );
        assert!(legs.is_empty(), "{capability:?}");
    }
    assert!(!r.has_view_client());
    assert!(r.daemon_peer("d2").is_none());
    assert_eq!(r.daemon_peer("d1").unwrap().id(), newer.id());
    drop(older);
    assert_eq!(r.daemon_peer("d1").unwrap().id(), newer.id());
    drop(newer);
    assert!(r.daemon_peer("d1").is_none());
}

const PEER_DAEMON: &str = "22222222-2222-2222-2222-222222222222";

fn peer_devices() -> (tempfile::TempDir, Devices, String) {
    let (dir, db) = fresh_db();
    let devices = Devices::new(Arc::new(db));
    let minted = devices
        .mint_peer(
            "11111111-1111-1111-1111-111111111111",
            PEER_DAEMON,
            "host",
            None,
            1,
        )
        .unwrap();
    (dir, devices, minted.credential_id)
}

/// A connection activated and registered, as the socket server does it.
fn link(
    r: &ClientRouter,
    guard: &PeerConnectionGuard,
) -> (Arc<FakePeer>, crate::client_router::PeerHandle) {
    let sender = Arc::new(FakePeer::default());
    let handle = r.add_daemon_peer(
        PEER_DAEMON.to_owned(),
        sender.clone(),
        Arc::new(guard.closing_check()),
    );
    (sender, handle)
}

#[tokio::test]
async fn a_replaced_or_revoked_connection_is_offline_and_is_sent_nothing() {
    let r = router(&FakeLocal::new(false));
    let (_dir, devices, credential) = peer_devices();
    let first = devices.register_peer_connection(&credential).unwrap();
    assert!(first.activate());
    let (sent, _h) = link(&r, &first);
    let held = r.daemon_peer(PEER_DAEMON).unwrap();

    // Activated, but not in the router yet.
    let second = devices.register_peer_connection(&credential).unwrap();
    assert!(second.activate());
    assert!(r.daemon_peer(PEER_DAEMON).is_none());
    assert!(
        r.call_daemon_peer(PEER_DAEMON, PeerRequest::ListRooms {}, T)
            .await
            .is_none()
    );
    let call = ClientCall::Peer {
        request: PeerRequest::ListRooms {},
    };
    assert_eq!(held.call(call, T).await, Err(CallError::Disconnected));
    assert_eq!(sent.calls(), 0);

    let (_sent2, h2) = link(&r, &second);
    assert_eq!(r.daemon_peer(PEER_DAEMON).unwrap().id(), h2.id());
    devices.revoke_peer(PEER_DAEMON, None, 2).unwrap();
    assert!(r.daemon_peer(PEER_DAEMON).is_none());
}

#[tokio::test]
async fn a_daemon_call_reaches_that_daemon_and_no_app_client() {
    let r = router(&FakeLocal::new(false));
    let (app, _ha) = peer(&r, ClientKind::App, &D);
    let open: Closing = Arc::new(|| false);
    let other = Arc::new(FakePeer::default());
    let _ho = r.add_daemon_peer("other".to_owned(), other.clone(), open.clone());
    let target = Arc::new(FakePeer::default());
    let h = r.add_daemon_peer(PEER_DAEMON.to_owned(), target.clone(), open);

    let call = r.call_daemon_peer(PEER_DAEMON, PeerRequest::ListRooms {}, T);
    let reply = Ok(Reply::Json(json!("rooms")));
    let (got, ()) = tokio::join!(call, target.answer(&h, 0, reply.clone()));
    assert_eq!(got, Some(Ok(reply)));
    assert!(matches!(target.sent.lock()[0].1, ClientCall::Peer { .. }));
    assert_eq!((target.calls(), other.calls(), app.calls()), (1, 0, 0));
    assert!(
        r.call_daemon_peer("nobody", PeerRequest::ListRooms {}, T)
            .await
            .is_none()
    );
}
