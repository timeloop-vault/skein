//! Dispatcher tests for the `peers` group: the accepted side (#1108). The
//! dialed side is in `peers_dialing_tests`, which shares the helpers here.

use std::sync::Arc;

use serde_json::Value;
use skein_proto::events::Replay;
use skein_proto::peers::{
    PEERS_CHANGED_EVENT, PeerDirection, PeerEntry, PeerLinkState, PeerList, PeerMinted,
};
use skein_proto::request::{DevicesRequest, PeersRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{Dispatcher, RequestContext};

pub(super) const PEER: &str = "bbbbbbbb-2222-2222-2222-222222222222";
pub(super) const UNKNOWN: &str = "cccccccc-3333-3333-3333-333333333333";

pub(super) fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

pub(super) async fn send(
    d: &Arc<Dispatcher>,
    ctx: &RequestContext,
    request: PeersRequest,
) -> Response {
    d.dispatch_with(ctx.clone(), Request::Peers(request), None)
        .await
}

pub(super) fn mint_req(peer: &str) -> PeersRequest {
    PeersRequest::Mint {
        peer_daemon_id: peer.to_owned(),
        name: "laptop".to_owned(),
    }
}

pub(super) async fn list(d: &Arc<Dispatcher>, ctx: &RequestContext) -> PeerList {
    serde_json::from_value(json_of(send(d, ctx, PeersRequest::List).await)).unwrap()
}

fn assert_refused_entry(p: &PeerEntry, reason: &str) {
    assert_eq!(p.state, PeerLinkState::Refused);
    assert_eq!(p.reason.as_deref(), Some(reason));
    assert!(!p.rooms_allowed);
}

/// A paired device's id.
pub(super) fn pair(d: &Dispatcher) -> String {
    let now = crate::review::now_ms();
    let opened = d.devices.open_pairing(None, None, now).unwrap();
    d.devices
        .redeem(opened.code.expose(), None, now)
        .unwrap()
        .device_id
}

pub(super) fn local() -> RequestContext {
    RequestContext::local(None)
}

/// mint, list, setRooms and revoke as `ctx`; `minted_by` is what `list` must
/// show as the minting device.
async fn manage(d: &Arc<Dispatcher>, ctx: RequestContext, minted_by: Option<String>) {
    let minted: PeerMinted =
        serde_json::from_value(json_of(send(d, &ctx, mint_req(PEER)).await)).unwrap();
    assert_ne!(minted.token, "");

    let peers = list(d, &ctx).await.peers;
    assert_eq!(peers.len(), 1);
    let p = &peers[0];
    assert_eq!(p.daemon_id, PEER);
    assert_eq!(p.label, "laptop");
    assert_eq!(p.direction, PeerDirection::Accepted);
    assert_eq!(p.credential_id.as_deref(), Some(&*minted.credential_id));
    assert_eq!(p.minted_by_device_id, minted_by);
    assert_eq!(p.state, PeerLinkState::Offline);
    assert_eq!(p.reason, None);
    assert!(!p.rooms_allowed);
    assert!(p.changed_ms > 0);

    let guard = d
        .devices
        .register_peer_connection(&minted.credential_id)
        .unwrap();
    assert_eq!(list(d, &ctx).await.peers[0].state, PeerLinkState::Offline);
    assert!(guard.activate());
    assert_eq!(list(d, &ctx).await.peers[0].state, PeerLinkState::Live);
    drop(guard);

    let set = PeersRequest::SetRooms {
        daemon_id: PEER.to_owned(),
        allowed: true,
    };
    json_of(send(d, &ctx, set).await);
    assert!(list(d, &ctx).await.peers[0].rooms_allowed);

    let revoke = PeersRequest::Revoke {
        daemon_id: PEER.to_owned(),
        credential_id: Some(minted.credential_id),
    };
    json_of(send(d, &ctx, revoke.clone()).await);
    json_of(send(d, &ctx, revoke).await);
    let peers = list(d, &ctx).await.peers;
    assert_eq!(peers.len(), 1);
    assert_refused_entry(&peers[0], "revoked");

    // A revoked credential is no link.
    let set = PeersRequest::SetRooms {
        daemon_id: PEER.to_owned(),
        allowed: true,
    };
    assert_eq!(send(d, &ctx, set).await.unwrap_err(), "unknown_daemon");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_manages_peers_and_records_no_device() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    manage(&d, local(), None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_manages_peers_and_is_recorded() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let device = pair(&d);
    let ctx = RequestContext::remote(Some(1), device.clone());
    manage(&d, ctx, Some(device)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_requests_get_their_codes() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let own = d.identity.daemon_id.clone();
    let code = |r: Response| r.unwrap_err();
    assert_eq!(code(send(&d, &local(), mint_req(&own)).await), "self_link");
    assert_eq!(
        code(send(&d, &local(), mint_req("../x")).await),
        "invalid_id"
    );
    let set = |id: &str| PeersRequest::SetRooms {
        daemon_id: id.to_owned(),
        allowed: true,
    };
    let revoke = |id: &str| PeersRequest::Revoke {
        daemon_id: id.to_owned(),
        credential_id: None,
    };
    assert_eq!(code(send(&d, &local(), set("x")).await), "invalid_id");
    assert_eq!(code(send(&d, &local(), revoke("x")).await), "invalid_id");
    assert_eq!(
        code(send(&d, &local(), set(UNKNOWN)).await),
        "unknown_daemon"
    );
    assert_eq!(
        code(send(&d, &local(), revoke(UNKNOWN)).await),
        "unknown_daemon"
    );
    assert_eq!(list(&d, &local()).await.peers.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_minting_device_leaves_its_credential_listed_as_revoked() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let device = pair(&d);
    let ctx = RequestContext::remote(None, device.clone());
    json_of(send(&d, &ctx, mint_req(PEER)).await);
    assert_eq!(list(&d, &local()).await.peers.len(), 1);
    let revoke = Request::Devices(DevicesRequest::Revoke { device_id: device });
    json_of(d.dispatch(revoke, None).await);
    let peers = list(&d, &local()).await.peers;
    assert_eq!(peers.len(), 1);
    assert_refused_entry(&peers[0], "revoked");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_minting_device_lists_as_expired_before_the_sweep() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    // Paired and minted in the past, so that the device has expired by now.
    let then = crate::review::now_ms() - 60_000;
    let opened = d.devices.open_pairing(None, Some(10), then).unwrap();
    let device = d
        .devices
        .redeem(opened.code.expose(), None, then)
        .unwrap()
        .device_id;
    let own = d.identity.daemon_id.clone();
    d.devices
        .mint_peer(&own, PEER, "laptop", Some(&device), then)
        .unwrap();
    d.devices.set_peer_rooms(PEER, true, then).unwrap();
    let peers = list(&d, &local()).await.peers;
    assert_eq!(peers.len(), 1);
    assert_refused_entry(&peers[0], "expired");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_built_daemon_broadcasts_peer_changes_with_a_seq() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let since = d.event_seq.current();
    let minted: PeerMinted =
        serde_json::from_value(json_of(send(&d, &local(), mint_req(PEER)).await)).unwrap();
    let Replay::Events { events, .. } = d.event_seq.subscribe(d.event_seq.instance_id(), since)
    else {
        panic!("gap");
    };
    let event = events
        .iter()
        .find(|e| e.event == PEERS_CHANGED_EVENT)
        .expect("emitted");
    let payload: Value = serde_json::from_str(&event.payload).unwrap();
    assert_eq!(payload["change"], "minted");
    assert_eq!(payload["seq"], event.seq);
    assert!(!event.payload.contains(&minted.token));
}
