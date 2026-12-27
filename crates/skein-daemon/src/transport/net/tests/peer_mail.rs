//! The live hooks and the mail transport over real links (#1111).

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use skein_proto::Request;
use skein_proto::peer::{PeerCaller, PeerRequest};
use skein_proto::peers::PeerLinkState;

use super::peer_dial_support::{A_ID, OTHER_ID, SideA, SideB, linked, now, recorder};
use super::support_http::eventually;
use crate::client_router::tests::support::{FakeLocal, FakePeer, router};
use crate::client_router::{ClientRouter, Closing, LiveHook};
use crate::db::test_support::fresh_db;
use crate::devices::Devices;
use crate::peer_link::PeerLinks;
use crate::peer_mail::{Attempt, LinkedTransport, PeerDirectory, PeerMailTransport};

const SPAN: Duration = Duration::from_secs(10);

type Seen = Arc<Mutex<Vec<String>>>;

fn hook() -> (LiveHook, Seen) {
    let seen = Seen::default();
    let into = Arc::clone(&seen);
    let hook: LiveHook = Arc::new(move |id: &str| into.lock().push(id.to_owned()));
    (hook, seen)
}

async fn heard(seen: &Seen, id: &str, times: usize) {
    eventually("the live hook", || seen.lock().len() >= times).await;
    assert_eq!(*seen.lock(), vec![id.to_owned(); times]);
}

fn mail() -> PeerRequest {
    PeerRequest::MailDeliver {
        message_id: "eeeeeeee-5555-4555-8555-555555555555".to_owned(),
        from: PeerCaller {
            room_id: "s1".to_owned(),
            harness_id: None,
            room_name: None,
            harness_name: None,
        },
        to: "s2".to_owned(),
        body: "hello".to_owned(),
        sent_ms: 1,
    }
}

fn no_clients() -> Arc<ClientRouter> {
    router(&FakeLocal::new(false))
}

/// A transport over `links`. No test here asks whether a daemon is linked.
fn transport(links: &Arc<PeerLinks>, clients: Arc<ClientRouter>) -> LinkedTransport {
    let (_dir, db) = fresh_db();
    let directory = PeerDirectory::new(Arc::clone(links), Devices::new(Arc::new(db)));
    LinkedTransport::new(Arc::clone(links), clients, directory)
}

#[tokio::test(flavor = "multi_thread")]
async fn both_hooks_fire_once_each_time_a_link_becomes_live() {
    let mut b = SideB::start().await;
    let a = SideA::start(A_ID, recorder());
    let (dialed, dialed_seen) = hook();
    let (accepted, accepted_seen) = hook();
    a.links.set_live_hook(dialed);
    // The daemon bound its own router's hook: serve over a fresh one.
    b.stop().await;
    b.daemon.clients = no_clients();
    b.daemon.clients.set_live_hook(accepted);
    b.listen().await;
    let token = b.mint(A_ID, None);
    a.links
        .link(b.link_at(b.addr.port(), &token), now())
        .unwrap();
    a.live().await;
    heard(&dialed_seen, &b.id, 1).await;
    heard(&accepted_seen, A_ID, 1).await;

    // A change that is not a new connection says nothing.
    a.links.set_rooms(&b.id, true, now()).unwrap();
    assert_eq!(dialed_seen.lock().len(), 1);

    b.stop().await;
    a.reaches(PeerLinkState::Offline, None).await;
    b.listen().await;
    a.live().await;
    heard(&dialed_seen, &b.id, 2).await;
    heard(&accepted_seen, A_ID, 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dialed_link_is_used_before_an_accepted_connection() {
    let (b, _proxy, a, _) = linked().await;
    // A connection from B that A must not pick while its own link is live.
    let clients = no_clients();
    let other = Arc::new(FakePeer::default());
    let open: Closing = Arc::new(|| false);
    let _handle = clients.add_daemon_peer(b.id.clone(), other.clone(), open);
    let transport = transport(&a.links, clients);
    assert!(transport.is_live(&b.id));
    let got = transport.deliver(&b.id, mail(), SPAN).await;
    // B's own answer: it has no room `s2`.
    assert_eq!(got, Attempt::Refused("not_found"));
    assert_eq!(other.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_accepted_connection_carries_it_when_nothing_is_dialed() {
    let (b, _proxy, _a, got) = linked().await;
    let transport = transport(&b.daemon.peer_links, Arc::clone(&b.daemon.clients));
    assert!(transport.is_live(A_ID));
    // The recorder's "pong" is no mail reply.
    let answer = transport.deliver(A_ID, mail(), SPAN).await;
    assert_eq!(answer, Attempt::NoAnswer("bad_reply"));
    let seen: Vec<String> = got.inner.seen.lock().iter().map(Request::name).collect();
    assert_eq!(seen, ["peer.mailDeliver"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_neither_connection_the_peer_is_offline() {
    let a = SideA::start(A_ID, recorder());
    let transport = transport(&a.links, no_clients());
    assert!(!transport.is_live(OTHER_ID));
    let got = transport.deliver(OTHER_ID, mail(), SPAN).await;
    assert_eq!(got, Attempt::NotNow("daemon_offline".to_owned()));
}
