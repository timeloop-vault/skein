//! `skein_client::Client` against the real network listener (#980): real TLS
//! over loopback, the real `NetListener` and `Devices`, the pinned key.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_client::{Client, CloseReason, ConnectError};
use skein_proto::request::FsRequest;
use skein_proto::wire::{ClientKind, Endpoint, Hello, RemoteEndpoint};
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::support::{Net, RemoteLink, no_lockout, start};
use super::support_http::eventually;
use crate::dispatch::ConnectionOrigin;
use crate::transport::tests::support::FakeLink;

const WAIT: Duration = Duration::from_secs(10);

fn pong_link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

fn hello() -> Hello {
    Hello::new(ClientKind::App, vec![])
}

fn endpoint(net: &Net, key_hash: &str, token: &str) -> Endpoint {
    Endpoint::Remote(RemoteEndpoint {
        addr: net.host_port(),
        key_hash: key_hash.to_owned(),
        token: token.to_owned(),
    })
}

async fn connect_with(net: &Net, key_hash: &str, token: &str) -> Result<Client, ConnectError> {
    tokio::time::timeout(
        WAIT,
        Client::connect(&endpoint(net, key_hash, token), hello()),
    )
    .await
    .expect("connect did not finish in time")
}

async fn connect(net: &Net, token: &str) -> Client {
    match connect_with(net, &net.key_hash, token).await {
        Ok(c) => c,
        Err(e) => panic!("connect failed: {e}"),
    }
}

async fn refused(net: &Net, token: &str) -> ConnectError {
    match connect_with(net, &net.key_hash, token).await {
        Ok(_) => panic!("the connect was accepted"),
        Err(e) => e,
    }
}

fn fast_sweep() -> NetLimits {
    NetLimits {
        expiry_sweep_interval: Duration::from_millis(50),
        ..no_lockout()
    }
}

fn now() -> i64 {
    crate::review::now_ms()
}

/// A device whose token expires `secs` from now.
fn pair_expiring(net: &Net, secs: u64) -> (String, String) {
    let opened = net.devices.open_pairing(None, Some(secs), now()).unwrap();
    let paired = net
        .devices
        .redeem(opened.code.expose(), None, now())
        .unwrap();
    (paired.device_id, paired.token.expose().to_owned())
}

async fn closes(client: &Client) {
    tokio::time::timeout(WAIT, client.closed())
        .await
        .expect("the connection did not close in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_token_with_the_right_key_connects_and_the_handler_sees_the_device() {
    let net = start(pong_link(), no_lockout()).await;
    let (id, token) = net.pair();
    let client = connect(&net, &token).await;
    assert_eq!(client.daemon_id(), "daemon-under-test");
    assert_eq!(client.host_name(), "host-under-test");
    assert_eq!(client.os(), Some(skein_proto::wire::HostOs::current()));
    let answer = tokio::time::timeout(WAIT, client.request(read("a")))
        .await
        .unwrap();
    assert_eq!(answer, Ok(Reply::Json(json!("pong"))));
    let contexts = net.link.contexts.lock().clone();
    assert_eq!(contexts.len(), 1);
    assert_eq!(
        contexts[0].origin,
        ConnectionOrigin::Remote {
            device_id: id.clone()
        }
    );
    assert_eq!(net.devices.connection_count(&id), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_key_hash_is_refused_and_the_server_never_sees_the_token() {
    // A real lockout: if the server had seen the token as a failure the next
    // connect would be 429.
    let limits = NetLimits {
        rate_base_delay: Duration::from_secs(30),
        rate_max_delay: Duration::from_secs(60),
        ..NetLimits::default()
    };
    let net = start(pong_link(), limits).await;
    let (id, token) = net.pair();
    let before = net
        .devices
        .list()
        .unwrap()
        .into_iter()
        .find(|d| d.id == id)
        .unwrap()
        .last_used_ms;
    // The hash of some other key: a valid 64-hex string that is not ours.
    let other = "ab".repeat(32);
    assert_ne!(other, net.key_hash);
    let Err(err) = connect_with(&net, &other, &token).await else {
        panic!("a wrong key was accepted")
    };
    assert!(matches!(err, ConnectError::KeyMismatch), "{err:?}");
    assert_eq!(net.devices.connection_count(&id), 0);
    assert_eq!(net.link.calls(), 0);
    // The token was never presented: the device was not used, and the address
    // is not locked out.
    let after = net
        .devices
        .list()
        .unwrap()
        .into_iter()
        .find(|d| d.id == id)
        .unwrap()
        .last_used_ms;
    assert_eq!(before, after);
    let client = connect(&net, &token).await;
    assert_eq!(
        client.request(read("p")).await,
        Ok(Reply::Json(json!("pong")))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_token_is_unauthorized() {
    let net = start(pong_link(), no_lockout()).await;
    let err = refused(&net, "not-a-token").await;
    assert!(matches!(err, ConnectError::Unauthorized), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_devices_token_is_unauthorized() {
    let net = start(pong_link(), no_lockout()).await;
    let (id, token) = net.pair();
    drop(connect(&net, &token).await);
    net.devices.revoke(&id, now()).unwrap();
    let err = refused(&net, &token).await;
    assert!(matches!(err, ConnectError::Unauthorized), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_token_is_unauthorized() {
    let net = start(pong_link(), no_lockout()).await;
    let token = net.pair_expired();
    let err = refused(&net, &token).await;
    assert!(matches!(err, ConnectError::Unauthorized), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_failed_attempt_the_next_one_is_rate_limited_with_a_retry_after() {
    let limits = NetLimits {
        rate_base_delay: Duration::from_secs(30),
        rate_max_delay: Duration::from_secs(60),
        ..NetLimits::default()
    };
    let net = start(pong_link(), limits).await;
    let (_, good) = net.pair();
    let err = refused(&net, "not-a-token").await;
    assert!(matches!(err, ConnectError::Unauthorized), "{err:?}");
    // Even the good token is locked out now.
    match refused(&net, &good).await {
        ConnectError::RateLimited { retry_after } => {
            assert!(retry_after >= Duration::from_secs(1), "{retry_after:?}");
            assert!(retry_after <= Duration::from_secs(30), "{retry_after:?}");
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_per_device_cap_refuses_one_more_connection_and_frees_a_slot_on_drop() {
    let limits = NetLimits {
        max_connections_per_device: 2,
        ..no_lockout()
    };
    let net = start(pong_link(), limits).await;
    let (id, token) = net.pair();
    let first = connect(&net, &token).await;
    let _second = connect(&net, &token).await;
    let err = refused(&net, &token).await;
    assert!(matches!(err, ConnectError::DeviceLimit), "{err:?}");
    assert_eq!(net.devices.connection_count(&id), 2);
    drop(first);
    eventually("a slot frees", || net.devices.connection_count(&id) == 1).await;
    let again = connect(&net, &token).await;
    assert_eq!(
        again.request(read("p")).await,
        Ok(Reply::Json(json!("pong")))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_connected_device_closes_the_client_with_reason_revoked() {
    let net = start(pong_link(), fast_sweep()).await;
    let (id, token) = net.pair();
    let client = connect(&net, &token).await;
    assert!(client.close_reason().is_none());
    net.devices.revoke(&id, now()).unwrap();
    closes(&client).await;
    assert_eq!(client.close_reason(), Some(CloseReason::Revoked));
    assert_eq!(
        client.request(read("p")).await,
        Err("daemon connection closed".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expiring_token_closes_the_client_with_reason_expired() {
    let net = start(pong_link(), fast_sweep()).await;
    let (_, token) = pair_expiring(&net, 1);
    let client = connect(&net, &token).await;
    closes(&client).await;
    assert_eq!(client.close_reason(), Some(CloseReason::Expired));
    assert_eq!(
        client.request(read("p")).await,
        Err("daemon connection closed".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_idle_client_answers_pings_and_outlives_the_silence_timeout() {
    let limits = NetLimits {
        ping_interval: Duration::from_millis(100),
        silence_timeout: Duration::from_millis(400),
        ..no_lockout()
    };
    let net = start(pong_link(), limits).await;
    let (id, token) = net.pair();
    let client = connect(&net, &token).await;
    // Three silence timeouts with nothing sent.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(client.close_reason().is_none());
    assert_eq!(net.devices.connection_count(&id), 1);
    assert!(net.link.closed.lock().is_empty(), "the server dropped it");
    assert_eq!(
        tokio::time::timeout(WAIT, client.request(read("p")))
            .await
            .unwrap(),
        Ok(Reply::Json(json!("pong")))
    );
}

/// A byte pattern that shows a shifted or truncated copy.
fn pattern(len: usize) -> String {
    "0123456789abcdefghijklmnopqrstuvwxyz"
        .chars()
        .cycle()
        .take(len)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_and_responses_of_several_mib_round_trip_intact() {
    // Answers a write with its own content as bytes.
    let link = RemoteLink::new(FakeLink::new(|request| {
        let reply = match request {
            Request::Fs(FsRequest::WriteFileText { content, .. }) => {
                Ok(Reply::Bytes(content.as_bytes().to_vec()))
            }
            _ => Err("unexpected".to_owned()),
        };
        (Duration::ZERO, reply)
    }));
    let net = start(link, no_lockout()).await;
    let (_, token) = net.pair();
    let client = connect(&net, &token).await;
    // Above the 64 KiB write chunk, and above the 4 MiB message cap, each way.
    for len in [200 * 1024, 5 * 1024 * 1024 + 123] {
        let content = pattern(len);
        let answer = tokio::time::timeout(
            Duration::from_secs(30),
            client.request(Request::Fs(FsRequest::WriteFileText {
                path: "big".into(),
                content: content.clone(),
                expected_mtime_ms: 0,
            })),
        )
        .await
        .unwrap();
        assert!(
            answer == Ok(Reply::Bytes(content.into_bytes())),
            "a payload of {len} bytes changed on the way"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_client_ends_the_servers_connection() {
    let net = start(pong_link(), no_lockout()).await;
    let (id, token) = net.pair();
    let client = connect(&net, &token).await;
    assert_eq!(net.devices.connection_count(&id), 1);
    drop(client);
    eventually("the connection is gone", || {
        net.devices.connection_count(&id) == 0
    })
    .await;
    eventually("the handler heard of the close", || {
        !net.link.closed.lock().is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_hello_of_a_device_records_its_client_kind() {
    let net = start(pong_link(), no_lockout()).await;
    let (id, token) = pair_expiring(&net, 600);
    let kind = || {
        let rows = net.devices.list().unwrap();
        rows.into_iter().find(|d| d.id == id).unwrap().kind
    };
    assert_eq!(kind(), None);
    let client = connect(&net, &token).await;
    assert_eq!(kind(), Some(hello().client_kind));
    drop(client);
}
