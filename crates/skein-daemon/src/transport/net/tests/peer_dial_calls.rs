//! Calls over a dialed link (#1109): what B may ask of A, why a request of
//! A's gets no answer, and that the token shows nowhere.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde_json::Value;
use skein_proto::request::{PeerRequest, PeersRequest};
use skein_proto::wire::{CaptureRect, ClientCall};
use skein_proto::{Reply, Request};

use super::peer_dial_support::{
    A_ID, OTHER_ID, Proxy, SideA, SideB, dispatcher_link, linked, now, recorder,
};
use super::support::RemoteLink;
use super::support_http::eventually;
use super::support_log::Captured;
use crate::peer_link::PeerCallError;
use crate::transport::tests::support::{FakeLink, within};

const SPAN: Duration = Duration::from_secs(10);

fn list_rooms() -> PeerRequest {
    PeerRequest::ListRooms {}
}

async fn ask(a: &SideA, id: &str) -> Result<skein_proto::Response, PeerCallError> {
    within("a request", a.links.request(id, list_rooms(), SPAN)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_and_capture_calls_are_refused_peer_scope() {
    let (b, _proxy, a, got) = linked().await;
    let agent = ClientCall::Agent {
        id: "1".into(),
        kind: "files.dirty".into(),
        args: Value::Null,
    };
    let capture = ClientCall::Capture {
        rect: CaptureRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        scale: 1.0,
    };
    for call in [agent, capture] {
        let peer = b.daemon.clients.daemon_peer(&a.id).unwrap();
        let answer = peer.call(call, SPAN).await;
        assert_eq!(answer, Ok(Err("peer_scope".to_owned())));
    }
    assert_eq!(got.calls(), 0);
    // The link is unharmed, and a peer request does reach A's handler.
    let answer = b
        .daemon
        .clients
        .call_daemon_peer(&a.id, list_rooms(), SPAN)
        .await;
    assert!(matches!(answer, Some(Ok(Ok(_)))), "{answer:?}");
    assert_eq!(got.calls(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_without_a_live_link_says_why() {
    let (b, _proxy, mut a, _) = linked().await;
    assert_eq!(ask(&a, OTHER_ID).await, Err(PeerCallError::UnknownDaemon));

    a.links.set_enabled(&b.id, false, now()).unwrap();
    assert_eq!(ask(&a, &b.id).await, Err(PeerCallError::Offline));

    a.links.set_enabled(&b.id, true, now()).unwrap();
    a.live().await;
    b.daemon.devices.revoke_peer(&a.id, None, now()).unwrap();
    a.refused("revoked").await;
    assert_eq!(ask(&a, &b.id).await, Err(PeerCallError::Offline));

    a.restart();
    a.links.unlink(&b.id).unwrap();
    assert_eq!(ask(&a, &b.id).await, Err(PeerCallError::UnknownDaemon));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_cut_off_or_unanswered_has_an_unknown_outcome() {
    let silent = FakeLink::new(|_| (Duration::from_secs(600), Err("late".to_owned())));
    let handler: Arc<RemoteLink> = RemoteLink::new(silent);
    let b = SideB::with_handler(handler.clone()).await;
    let a = SideA::start(A_ID, recorder());
    let token = b.mint(A_ID, None);
    a.links
        .link(b.link_at(b.addr.port(), &token), now())
        .unwrap();
    a.live().await;
    b.has_peer(A_ID, true).await;

    let timed_out = a
        .links
        .request(&b.id, list_rooms(), Duration::from_millis(200))
        .await;
    assert_eq!(timed_out, Err(PeerCallError::OutcomeUnknown));

    let cut = async {
        eventually("b has the second request", || handler.calls() == 2).await;
        b.daemon.devices.revoke_peer(A_ID, None, now()).unwrap();
    };
    let request = a
        .links
        .request(&b.id, list_rooms(), Duration::from_secs(30));
    let (answer, ()) = within("cut off", async { tokio::join!(request, cut) }).await;
    assert_eq!(answer, Err(PeerCallError::OutcomeUnknown));
}

#[tokio::test(flavor = "multi_thread")]
async fn pausing_with_a_hung_handler_closes_the_link_at_once() {
    const HANG: Duration = Duration::from_secs(3);
    let handler = RemoteLink::new(FakeLink::new(|_| (HANG, Ok(Reply::Json(Value::Null)))));
    let b = SideB::start().await;
    b.no_listing();
    let mut a = SideA::start(A_ID, handler.clone());
    let token = b.mint(A_ID, None);
    a.links
        .link(b.link_at(b.addr.port(), &token), now())
        .unwrap();
    a.live().await;
    b.has_peer(A_ID, true).await;

    let call = b.daemon.clients.call_daemon_peer(A_ID, list_rooms(), SPAN);
    let pause = async {
        eventually("a has the request", || handler.calls() == 1).await;
        let paused = Instant::now();
        a.links.set_enabled(&b.id, false, now()).unwrap();
        b.has_peer(A_ID, false).await;
        paused.elapsed()
    };
    let (answer, gone_after) = within("paused", async { tokio::join!(call, pause) }).await;
    assert!(gone_after < HANG / 2, "the link stayed open {gone_after:?}");
    // The handler was not aborted, but its answer reaches nobody.
    assert!(matches!(answer, Some(Err(_))), "{answer:?}");

    tokio::time::sleep(HANG).await;
    a.restart();
    assert!(b.peer_of(A_ID).is_none(), "a paused link was dialed");
}

/// The token as it could be printed: raw and base64.
fn spellings(token: &str) -> [String; 3] {
    [
        token.to_owned(),
        STANDARD_NO_PAD.encode(token),
        URL_SAFE_NO_PAD.encode(token),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dialed_token_shows_in_no_log_event_or_list() {
    let captured = Captured::global();
    let b = SideB::start().await;
    let proxy = Proxy::to(b.addr).await;
    let a = SideA::start(A_ID, recorder());
    let token = b.mint(A_ID, None);
    let link = b.link_at(proxy.port, &token);
    let mut seen = vec![format!("{link:?}")];
    a.links.link(link, now()).unwrap();
    a.live().await;
    b.has_peer(A_ID, true).await;
    let answer = a.links.request(&b.id, list_rooms(), SPAN).await;
    seen.push(format!("{answer:?}"));
    seen.push(format!("{:?}", a.links.entries()));

    b.daemon.devices.revoke_peer(A_ID, None, now()).unwrap();
    a.refused("revoked").await;
    seen.push(format!("{:?}", a.links.entries()));
    let listed = dispatcher_link(&b.daemon)
        .request(Request::Peers(PeersRequest::List), None)
        .await;
    match listed {
        Ok(Reply::Json(value)) => seen.push(value.to_string()),
        other => panic!("no list: {other:?}"),
    }
    a.links.unlink(&b.id).unwrap();
    assert_eq!(a.links.entries().len(), 0);
    assert!(
        a.events
            .changes()
            .iter()
            .any(|(_, state)| state == "refused")
    );
    seen.extend(a.events.raw());

    // The capture does see the dialer and the client.
    eventually("the lines are logged", || {
        let lines = captured.lines();
        ["peer link is live", "peer link refused"]
            .iter()
            .all(|what| {
                lines
                    .iter()
                    .any(|l| l.contains("skein_daemon::peer_link") && l.contains(what))
            })
    })
    .await;
    seen.extend(captured.lines());
    for spelling in spellings(&token) {
        for text in &seen {
            assert!(!text.contains(&spelling), "token shown: {text}");
        }
    }
}
