//! What ends a dialed link for good, and the one refusal that is retried
//! (#1109). A terminal refusal means no further connection attempt.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{SinkExt, StreamExt};
use skein_proto::PROTO_VERSION;
use skein_proto::peers::PeerLinkState;
use skein_proto::request::{PeerLink, PeerRequest};
use skein_proto::wire::{FrameKind, HelloReply};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message;

use super::super::server_config;
use super::peer_dial_support::{
    A_ID, BACKOFF, OTHER_ID, Proxy, SideA, SideB, linked, now, recorder,
};
use super::support_http::eventually;
use super::support_ws::frame_bytes;
use crate::peer_link::PeerCallError;
use crate::peer_link::store::{Loaded, PeerStore};
use crate::tls_identity::TlsIdentity;

/// B and a proxy, and an A with no link yet.
async fn unlinked(a_id: &str) -> (SideB, Proxy, SideA) {
    let b = SideB::start().await;
    let proxy = Proxy::to(b.addr).await;
    let a = SideA::start(a_id, recorder());
    (b, proxy, a)
}

/// The link is refused with `reason` after `attempts` connections, and stays.
async fn is_terminal(a: &SideA, proxy: &Proxy, reason: &str, attempts: usize) {
    a.refused(reason).await;
    proxy.stays_at(attempts).await;
    assert_eq!(a.entry().reason.as_deref(), Some(reason));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoke_of_the_live_link_is_terminal() {
    let (b, proxy, a, _) = linked().await;
    b.daemon.devices.revoke_peer(&a.id, None, now()).unwrap();
    is_terminal(&a, &proxy, "revoked", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_credential_is_unauthorized_and_terminal() {
    let (b, proxy, a) = unlinked(A_ID).await;
    let token = b.mint(A_ID, None);
    b.daemon.devices.revoke_peer(A_ID, None, now()).unwrap();
    a.links.link(b.link_at(proxy.port, &token), now()).unwrap();
    is_terminal(&a, &proxy, "unauthorized", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_expiry_of_the_minting_device_is_terminal() {
    let (b, proxy, a) = unlinked(A_ID).await;
    let devices = &b.daemon.devices;
    let opened = devices.open_pairing(None, Some(600), now()).unwrap();
    let device = devices.redeem(opened.code.expose(), None, now()).unwrap();
    let token = b.mint(A_ID, Some(&device.device_id));
    a.links.link(b.link_at(proxy.port, &token), now()).unwrap();
    a.live().await;
    // The listener's sweep, run with a clock past the device's expiry: a
    // short real expiry would race the dial on a loaded machine.
    devices.close_expired_peers(now() + 3_600_000).unwrap();
    is_terminal(&a, &proxy, "expired", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_pinned_key_is_terminal() {
    let (b, proxy, a) = unlinked(A_ID).await;
    let token = b.mint(A_ID, None);
    let link = PeerLink {
        key_hash: "ab".repeat(32),
        ..b.link_at(proxy.port, &token)
    };
    a.links.link(link, now()).unwrap();
    is_terminal(&a, &proxy, "key_mismatch", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_that_answers_as_another_one_is_terminal() {
    let (b, proxy, a) = unlinked(A_ID).await;
    let token = b.mint(A_ID, None);
    let link = PeerLink {
        daemon_id: OTHER_ID.to_owned(),
        ..b.link_at(proxy.port, &token)
    };
    a.links.link(link, now()).unwrap();
    is_terminal(&a, &proxy, "wrong_daemon", 1).await;
    b.has_peer(A_ID, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_credential_of_another_daemon_is_refused_wrong_daemon() {
    let (b, proxy, a) = unlinked(A_ID).await;
    let token = b.mint(OTHER_ID, None);
    a.links.link(b.link_at(proxy.port, &token), now()).unwrap();
    is_terminal(&a, &proxy, "wrong_daemon", 1).await;
    b.has_peer(A_ID, false).await;
}

/// A dialer that is B itself: a copied data dir, say.
#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_dialing_itself_is_refused_self_link() {
    let b = SideB::start().await;
    let proxy = Proxy::to(b.addr).await;
    let a = SideA::start(&b.id, recorder());
    // A link never names the daemon's own id, so it names another one.
    let token = b.mint(OTHER_ID, None);
    let link = PeerLink {
        daemon_id: OTHER_ID.to_owned(),
        ..b.link_at(proxy.port, &token)
    };
    a.links.link(link, now()).unwrap();
    is_terminal(&a, &proxy, "self_link", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_dialer_takes_over_and_the_first_stays_out() {
    let (b, proxy, first, _) = linked().await;
    let older = b.peer_of(A_ID).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    for loaded in PeerStore::new(first.dir.path()).load_all(A_ID).0 {
        let Loaded::Record(record) = loaded else {
            panic!("the first dialer's file is unusable");
        };
        store.save(&record).unwrap();
    }

    let second = SideA::over(dir, A_ID, recorder());
    second.live().await;
    is_terminal(&first, &proxy, "replaced", 2).await;
    second.live().await;
    let newer = b.peer_of(A_ID).expect("the second is registered");
    assert_ne!(newer, older);
}

/// A TLS WebSocket that refuses every hello as a newer protocol version.
async fn newer_daemon() -> (u16, String, Arc<AtomicUsize>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let identity = TlsIdentity::load_or_create(dir.path()).unwrap();
    let acceptor = TlsAcceptor::from(server_config(&identity).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = accepted.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let tls = acceptor.accept(tcp).await.ok()?;
                let mut ws = tokio_tungstenite::accept_async(tls).await.ok()?;
                ws.next().await?.ok()?;
                let reply = HelloReply::Refused {
                    proto_version: PROTO_VERSION + 1,
                    client_proto_version: PROTO_VERSION,
                    message: "newer".to_owned(),
                    code: None,
                };
                let body = serde_json::to_vec(&reply).ok()?;
                let frame = frame_bytes(FrameKind::HelloReply, 0, &body);
                ws.send(Message::binary(frame)).await.ok()?;
                while ws.next().await.is_some_and(|m| m.is_ok()) {}
                Some(())
            });
        }
    });
    (port, identity.spki_sha256_hex().to_owned(), accepted, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn another_protocol_version_is_incompatible_and_retried() {
    let (port, key_hash, accepted, _dir) = newer_daemon().await;
    let a = SideA::start(A_ID, recorder());
    let link = PeerLink {
        daemon_id: OTHER_ID.to_owned(),
        address: "127.0.0.1".to_owned(),
        port,
        key_hash,
        token: "a-token".to_owned(),
        label: "newer".to_owned(),
    };
    a.links.link(link, now()).unwrap();
    a.reaches(PeerLinkState::Incompatible, None).await;
    eventually("retried", || accepted.load(Ordering::SeqCst) >= 3).await;
    assert_eq!(a.entry().state, PeerLinkState::Incompatible);
    let answer = a
        .links
        .request(OTHER_ID, PeerRequest::ListRooms {}, BACKOFF)
        .await;
    assert_eq!(answer, Err(PeerCallError::Incompatible));
}
