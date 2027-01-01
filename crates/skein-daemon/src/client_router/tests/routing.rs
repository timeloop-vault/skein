//! Which clients a request is routed to.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use skein_proto::request::Reply;
use skein_proto::wire::{Capability, ClientCall, ClientKind};

use super::support::{FakeLocal, FakePeer, peer, router};
use crate::client_router::{NO_WEBVIEW, all_answers, first_success};

const T: Duration = Duration::from_secs(5);

#[tokio::test(start_paused = true)]
async fn only_peers_with_the_capability_are_asked() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    let (design, hd) = peer(&r, ClientKind::App, &[Capability::Design]);
    let (tray, _ht) = peer(&r, ClientKind::Tray, &[]);
    let (dirty, _hf) = peer(&r, ClientKind::App, &[Capability::FilesDirty]);

    let legs = r.peer_legs(Capability::Design, "design.state", &json!({}), T);
    assert_eq!(legs.len(), 1);
    let ask = first_success(legs);
    let answer = design.answer(&hd, 0, Ok(Reply::Json(json!({ "ok": 1 }))));
    let (got, ()) = tokio::join!(ask, answer);

    assert_eq!(got.unwrap(), json!({ "ok": 1 }));
    assert_eq!(design.calls(), 1);
    assert_eq!(tray.calls(), 0);
    assert_eq!(dirty.calls(), 0);
    let (_, call) = design.sent.lock()[0].clone();
    match call {
        ClientCall::Agent { kind, args, .. } => {
            assert_eq!(kind, "design.state");
            assert_eq!(args, json!({}));
        }
        other @ (ClientCall::Capture { .. } | ClientCall::Peer { .. }) => panic!("{other:?}"),
    }
    assert_eq!(
        r.peer_legs(Capability::FilesDirty, "files.dirty", &json!({}), T)
            .len(),
        1
    );
}

#[tokio::test]
async fn with_no_capable_client_both_asks_say_no_webview() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    let (_tray, _h) = peer(&r, ClientKind::Tray, &[]);
    let legs = r.peer_legs(Capability::Design, "design.state", &json!({}), T);
    assert!(legs.is_empty());
    assert_eq!(first_success(legs).await.unwrap_err(), NO_WEBVIEW);
    assert_eq!(all_answers(Vec::new()).await.unwrap_err(), NO_WEBVIEW);
}

/// #1107: the local client is no peer daemon.
#[test]
fn the_attached_local_client_never_counts_for_peer() {
    let r = router(&FakeLocal::new(true));
    assert!(r.has_client_for(Capability::Design));
    assert!(!r.has_client_for(Capability::Peer));
}

#[test]
fn availability_follows_local_attachment_and_peer_capabilities() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    assert!(!r.has_client_for(Capability::Design));
    assert!(!r.has_view_client());

    let (_tray, tray) = peer(&r, ClientKind::Tray, &[Capability::Capture]);
    assert!(r.has_client_for(Capability::Capture));
    assert!(!r.has_client_for(Capability::Design));
    assert!(!r.has_view_client(), "a tray mounts no views");

    let (_app, app) = peer(&r, ClientKind::App, &[Capability::Design]);
    assert!(r.has_client_for(Capability::Design));
    assert!(r.has_view_client());
    drop(app);
    assert!(!r.has_client_for(Capability::Design));
    assert!(!r.has_view_client());
    drop(tray);
    assert!(!r.has_client_for(Capability::Capture));

    local.attached.store(true, Ordering::SeqCst);
    assert!(r.has_client_for(Capability::FilesDirty));
    assert!(r.has_view_client());
}

#[test]
fn only_an_app_on_this_machine_counts_as_a_local_view() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    let sender = Arc::new(FakePeer::default());
    let remote = r.add_peer(ClientKind::App, false, Vec::new(), sender);
    assert!(r.has_view_client());
    assert!(!r.has_local_view_client());

    let (_p, app) = peer(&r, ClientKind::App, &[]);
    assert!(r.has_local_view_client());
    drop(app);
    assert!(!r.has_local_view_client());
    drop(remote);

    local.attached.store(true, Ordering::SeqCst);
    assert!(r.has_local_view_client());
}

#[test]
fn peers_are_listed_in_connection_order_and_leave_on_drop() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    let (_a, ha) = peer(&r, ClientKind::App, &[Capability::Design]);
    let (_b, _hb) = peer(&r, ClientKind::App, &[Capability::Design]);
    let (_c, _hc) = peer(&r, ClientKind::Cli, &[Capability::Design]);
    let labels = |r: &crate::client_router::ClientRouter| {
        r.peers_with(Capability::Design)
            .iter()
            .map(|p| p.label())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(&r), ["app client 1", "app client 2", "cli client 3"]);
    drop(ha);
    assert_eq!(labels(&r), ["app client 2", "cli client 3"]);
}
