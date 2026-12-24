//! What closes a peer connection (#1108), and that its token is never logged.

use std::time::Duration;

use skein_proto::wire::{Capability, ClientKind};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::peer_support::{
    OWN, PEER, Rig, good_hello, hello_of, peer_connection, rig, round_trip, say,
};
use super::revocation::close_of;
use super::support::refusal_of;
use super::support_http::eventually;
use super::support_log::Captured;
use super::support_ws::{FrameWs, future_hello_bytes, request_bytes, try_ws};

const SPAN: Duration = Duration::from_secs(10);

fn now() -> i64 {
    crate::review::now_ms()
}

/// The connection is closed with `reason`, the token no longer upgrades and
/// nothing stays registered.
async fn is_shut_out(rig: &Rig, mut c: FrameWs, credential: &str, token: &str, reason: &str) {
    let (code, got) = close_of(&mut c.ws, SPAN).await;
    assert_eq!((code, got.as_str()), (1008, reason));
    let err = try_ws(&rig.net, token).await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    eventually("unregistered", || {
        rig.router.daemon_peer(PEER).is_none() && !rig.net.devices.is_peer_connected(credential)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_minting_device_closes_the_link_as_revoked() {
    let rig = rig().await;
    let (device, _) = rig.net.pair();
    let (credential, token) = rig.net.mint_peer(OWN, PEER, Some(&device));
    let c = peer_connection(&rig.net, &token).await;
    rig.net.devices.revoke(&device, now()).unwrap();
    is_shut_out(&rig, c, &credential, &token, "revoked").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sweep_closes_the_link_when_the_minting_device_expires() {
    let rig = rig().await;
    let opened = rig.net.devices.open_pairing(None, Some(3), now()).unwrap();
    let device = rig
        .net
        .devices
        .redeem(opened.code.expose(), None, now())
        .unwrap();
    let (credential, token) = rig.net.mint_peer(OWN, PEER, Some(&device.device_id));
    let c = peer_connection(&rig.net, &token).await;
    is_shut_out(&rig, c, &credential, &token, "expired").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_peer_closes_the_link() {
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let c = peer_connection(&rig.net, &token).await;
    rig.net.devices.revoke_peer(PEER, None, now()).unwrap();
    // At once, before the connection has torn down.
    assert!(rig.router.daemon_peer(PEER).is_none());
    is_shut_out(&rig, c, &credential, &token, "revoked").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_connection_replaces_the_older_and_stays_registered() {
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let mut first = peer_connection(&rig.net, &token).await;
    let older = rig.router.daemon_peer(PEER).unwrap().id();
    let mut second = peer_connection(&rig.net, &token).await;
    let newer = rig.router.daemon_peer(PEER).unwrap().id();
    assert_ne!(older, newer);
    let (code, reason) = close_of(&mut first.ws, SPAN).await;
    assert_eq!((code, reason.as_str()), (1008, "replaced"));
    // The first one's teardown has run; the second is still there.
    eventually("the first is torn down", || {
        rig.net.link.closed.lock().len() == 1
    })
    .await;
    assert_eq!(rig.router.daemon_peer(PEER).unwrap().id(), newer);
    assert!(rig.net.devices.is_peer_connected(&credential));
    round_trip(&mut second, 2).await;
    rig.net.devices.revoke_peer(PEER, None, now()).unwrap();
    let (_, reason) = close_of(&mut second.ws, SPAN).await;
    assert_eq!(reason, "revoked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_token_is_never_logged() {
    let captured = Captured::global();
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let mut c = peer_connection(&rig.net, &token).await;
    c.send(request_bytes(
        2,
        &skein_proto::Request::Rooms(skein_proto::request::RoomsRequest::Flush),
    ))
    .await;
    assert!(c.response().await.1.is_err());
    let secret = "do-not-log-this-daemon-id";
    let bytes = hello_of(
        skein_proto::wire::ClientKind::Daemon,
        &[skein_proto::wire::Capability::Peer],
        Some(secret),
    );
    let (_refused, _) = say(&rig.net, &token, bytes).await;
    let (_third, _) = say(&rig.net, &token, good_hello()).await;
    rig.net.devices.revoke_peer(PEER, None, now()).unwrap();
    try_ws(&rig.net, &token).await.expect_err("refused");

    let id = format!("credential={credential}");
    eventually("the lines are logged", || {
        let lines = captured.lines();
        [
            "network connection accepted",
            "peer request refused",
            "peer hello refused",
            "network connection ended",
        ]
        .iter()
        .all(|what| lines.iter().any(|l| l.contains(what) && l.contains(&id)))
    })
    .await;
    for line in captured.lines() {
        assert!(!line.contains(&token), "peer token logged: {line}");
        assert!(!line.contains(secret), "peer-supplied text logged: {line}");
    }
}

/// The live link `c` answers and is still the registered one.
async fn still_live(rig: &Rig, c: &mut FrameWs, credential: &str, id: u64, channel: u32) {
    round_trip(c, channel).await;
    assert_eq!(rig.router.daemon_peer(PEER).unwrap().id(), id);
    assert!(rig.net.devices.is_peer_connected(credential));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_short_of_an_accepted_hello_replaces_the_live_link() {
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let mut live = peer_connection(&rig.net, &token).await;
    let id = rig.router.daemon_peer(PEER).unwrap().id();

    // A plain GET with a good token and no upgrade headers.
    let mut tls = rig.net.tls().await;
    let head = format!(
        "GET /ws HTTP/1.1\r\nhost: skeind\r\nauthorization: Bearer {token}\r\n\
         connection: close\r\n\r\n"
    );
    tls.write_all(head.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    let _ = tls.read_to_end(&mut answer).await;
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 4"), "{answer}");
    still_live(&rig, &mut live, &credential, id, 2).await;

    // A refused hello, then another protocol version.
    let wrong = hello_of(ClientKind::Daemon, &[Capability::Peer], Some(OWN));
    for bytes in [wrong, future_hello_bytes()] {
        let (mut c, reply) = say(&rig.net, &token, bytes).await;
        assert_eq!(reply["status"], serde_json::json!("refused"));
        c.until_end().await;
    }
    still_live(&rig, &mut live, &credential, id, 3).await;

    // No hello at all.
    let _silent = FrameWs::connect(&rig.net, &token).await;
    still_live(&rig, &mut live, &credential, id, 4).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pending_connection_is_not_live_and_a_revoke_closes_it() {
    let rig = rig().await;
    let (credential, token) = rig.net.mint_peer(OWN, PEER, None);
    let mut c = FrameWs::connect(&rig.net, &token).await;
    assert!(!rig.net.devices.is_peer_connected(&credential));
    rig.net.devices.revoke_peer(PEER, None, now()).unwrap();
    let (code, reason) = close_of(&mut c.ws, SPAN).await;
    assert_eq!((code, reason.as_str()), (1008, "revoked"));
    rig.assert_unregistered();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sweep_closes_a_pending_connection() {
    let rig = rig().await;
    let opened = rig.net.devices.open_pairing(None, Some(3), now()).unwrap();
    let device = rig
        .net
        .devices
        .redeem(opened.code.expose(), None, now())
        .unwrap();
    let (_, token) = rig.net.mint_peer(OWN, PEER, Some(&device.device_id));
    // Upgraded and silent; the 5 s hello timeout is past the 3 s expiry.
    let mut c = FrameWs::connect(&rig.net, &token).await;
    let (code, reason) = close_of(&mut c.ws, SPAN).await;
    assert_eq!((code, reason.as_str()), (1008, "expired"));
    rig.assert_unregistered();
}

#[tokio::test(flavor = "multi_thread")]
async fn pending_connections_of_a_credential_are_capped() {
    let rig = rig().await;
    let (_, token) = rig.net.mint_peer(OWN, PEER, None);
    let mut pending = Vec::new();
    for _ in 0..8 {
        pending.push(FrameWs::connect(&rig.net, &token).await);
    }
    let err = try_ws(&rig.net, &token).await.expect_err("over the cap");
    assert_eq!(refusal_of(&err).0, 429);
}
