//! Dispatcher tests for the dialed side of the `peers` group (#1109). The
//! daemon is built but its links are never started, so nothing dials.

use std::sync::Arc;

use serde_json::Value;
use skein_proto::Reply;
use skein_proto::events::Replay;
use skein_proto::peers::{PEERS_CHANGED_EVENT, PeerDirection, PeerLinkState, PeerMinted};
use skein_proto::request::{DaemonRequest, PeerLink, PeerRequest, PeersRequest};
use skein_proto::{Request, Response};
use tempfile::TempDir;

use super::peers_tests::{PEER, UNKNOWN, json_of, list, local, mint_req, pair, send};
use super::test_support::test_dispatcher;
use super::{Dispatcher, RequestContext};

const TOKEN: &str = "sEcReT-peer-token";

fn link_to(daemon_id: &str) -> PeerLink {
    PeerLink {
        daemon_id: daemon_id.to_owned(),
        address: "host.example".to_owned(),
        port: 7443,
        key_hash: "ab".repeat(32),
        token: TOKEN.to_owned(),
        label: "build box".to_owned(),
    }
}

fn link_req() -> PeersRequest {
    PeersRequest::Link(link_to(PEER))
}

fn unlink_req(id: &str) -> PeersRequest {
    PeersRequest::Unlink {
        daemon_id: id.to_owned(),
    }
}

fn enabled_req(id: &str, enabled: bool) -> PeersRequest {
    PeersRequest::SetEnabled {
        daemon_id: id.to_owned(),
        enabled,
    }
}

fn rooms_req(id: &str, allowed: bool) -> PeersRequest {
    PeersRequest::SetRooms {
        daemon_id: id.to_owned(),
        allowed,
    }
}

/// Sends as the local socket and checks the reply carries no token.
async fn run(d: &Arc<Dispatcher>, request: PeersRequest) -> Response {
    let r = send(d, &local(), request).await;
    assert!(!format!("{r:?}").contains(TOKEN), "{r:?}");
    r
}

/// `(change, state)` of the peers events after `since`, none with the token,
/// and the seq to read on from.
fn events(d: &Dispatcher, since: u64) -> (Vec<(String, String)>, u64) {
    let Replay::Events { events, .. } = d.event_seq.subscribe(d.event_seq.instance_id(), since)
    else {
        panic!("gap");
    };
    let changes = events
        .iter()
        .filter(|e| e.event == PEERS_CHANGED_EVENT)
        .map(|e| {
            assert!(!e.payload.contains(TOKEN), "{}", e.payload);
            let v: Value = serde_json::from_str(&e.payload).unwrap();
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
            (s("change"), s("state"))
        })
        .collect();
    (changes, d.event_seq.current())
}

fn ev(change: &str, state: &str) -> (String, String) {
    (change.to_owned(), state.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_links_pauses_and_unlinks() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let since = d.event_seq.current();
    json_of(run(&d, link_req()).await);

    let peers = list(&d, &local()).await.peers;
    assert_eq!(peers.len(), 1);
    let p = &peers[0];
    assert_eq!((&*p.daemon_id, &*p.label), (PEER, "build box"));
    assert_eq!(p.direction, PeerDirection::Dialed);
    assert_eq!(p.credential_id, None);
    assert_eq!(p.state, PeerLinkState::Offline);
    assert!(!p.rooms_allowed);
    assert!(p.changed_ms > 0);

    json_of(run(&d, enabled_req(PEER, false)).await);
    assert_eq!(
        list(&d, &local()).await.peers[0].state,
        PeerLinkState::Paused
    );
    json_of(run(&d, enabled_req(PEER, true)).await);
    json_of(run(&d, unlink_req(PEER)).await);
    assert_eq!(list(&d, &local()).await.peers.len(), 0);
    assert_eq!(
        events(&d, since).0,
        [
            ev("linked", "offline"),
            ev("paused", "paused"),
            ev("resumed", "offline"),
            ev("unlinked", ""),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_local_socket_dials() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    json_of(run(&d, link_req()).await);
    let device = RequestContext::remote(None, pair(&d));
    let peer = RequestContext::peer(None, PEER.to_owned(), None);
    let requests = [
        PeersRequest::Link(link_to(UNKNOWN)),
        unlink_req(PEER),
        enabled_req(PEER, false),
    ];
    for request in requests {
        for (ctx, code) in [(&device, "local_only"), (&peer, "peer_scope")] {
            let r = send(&d, ctx, request.clone()).await;
            assert_eq!(r.unwrap_err(), code, "{request:?}");
        }
    }
    // A device still sees the link, unchanged.
    let peers = list(&d, &device).await.peers;
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].state, PeerLinkState::Offline);
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_dialing_requests_get_their_codes() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let own = d.identity.daemon_id.clone();
    let mut bad = link_to(PEER);
    bad.port = 0;
    let cases = [
        (PeersRequest::Link(link_to(&own)), "self_link"),
        (PeersRequest::Link(link_to("../x")), "invalid_id"),
        (PeersRequest::Link(bad), "invalid_link"),
        (unlink_req("x"), "invalid_id"),
        (unlink_req(UNKNOWN), "unknown_daemon"),
        (enabled_req("x", true), "invalid_id"),
        (enabled_req(UNKNOWN, true), "unknown_daemon"),
    ];
    for (request, code) in cases {
        let what = format!("{request:?}");
        assert_eq!(run(&d, request).await.unwrap_err(), code, "{what}");
    }
    assert_eq!(list(&d, &local()).await.peers.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn set_rooms_reaches_whichever_sides_exist() {
    for (dialed, accepted) in [(false, false), (true, false), (false, true), (true, true)] {
        let data = TempDir::new().unwrap();
        let d = test_dispatcher(data.path());
        if accepted {
            let minted: PeerMinted =
                serde_json::from_value(json_of(run(&d, mint_req(PEER)).await)).unwrap();
            assert_ne!(minted.token, "");
        }
        if dialed {
            json_of(run(&d, link_req()).await);
        }
        let since = d.event_seq.current();
        let what = format!("dialed {dialed}, accepted {accepted}");
        let r = run(&d, rooms_req(PEER, true)).await;
        if !dialed && !accepted {
            assert_eq!(r.unwrap_err(), "unknown_daemon");
            assert_eq!(events(&d, since).0.len(), 0);
            continue;
        }
        json_of(r);
        let sides = usize::from(dialed) + usize::from(accepted);
        let (changes, since) = events(&d, since);
        assert_eq!(changes, vec![ev("roomsOn", ""); sides], "{what}");
        let peers = list(&d, &local()).await.peers;
        assert_eq!(peers.len(), sides, "{what}");
        assert!(peers.iter().all(|p| p.rooms_allowed), "{what}");
        if sides == 2 {
            // Dialed entries come first.
            assert_eq!(peers[0].direction, PeerDirection::Dialed);
            assert_eq!(peers[1].direction, PeerDirection::Accepted);
        }

        // The same value again changes nothing and says nothing.
        json_of(run(&d, rooms_req(PEER, true)).await);
        let (changes, since) = events(&d, since);
        assert_eq!(changes.len(), 0, "{what}");

        json_of(run(&d, rooms_req(PEER, false)).await);
        assert_eq!(
            events(&d, since).0,
            vec![ev("roomsOff", ""); sides],
            "{what}"
        );
        let peers = list(&d, &local()).await.peers;
        assert!(peers.iter().all(|p| !p.rooms_allowed), "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_over_a_dialed_link_reaches_the_peer_group_only() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let ctx = RequestContext::peer(None, PEER.to_owned(), None);
    let ask = Request::Peer(PeerRequest::ListRooms {});
    let r = d.dispatch_with(ctx.clone(), ask, None).await;
    assert!(matches!(r, Ok(Reply::Json(_))), "{r:?}");
    let others = [
        Request::Daemon(DaemonRequest::Status),
        Request::Peers(PeersRequest::List),
        Request::Peers(rooms_req(PEER, true)),
        Request::Peers(mint_req(UNKNOWN)),
    ];
    for request in others {
        let what = format!("{request:?}");
        let r = d.dispatch_with(ctx.clone(), request, None).await;
        assert_eq!(r.unwrap_err(), "peer_scope", "{what}");
    }
}
