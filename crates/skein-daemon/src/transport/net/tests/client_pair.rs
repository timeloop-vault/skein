//! `skein_client::pair` against the real `POST /pair` (#980).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_client::{Client, PairError, pair};
use skein_proto::wire::{ClientKind, Endpoint, Hello, RemoteEndpoint};
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::support::{Net, RemoteLink, no_lockout, start};
use crate::transport::tests::support::FakeLink;

const WAIT: Duration = Duration::from_secs(10);

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

async fn pair_with(
    net: &Net,
    key_hash: &str,
    code: &str,
    name: Option<&str>,
) -> Result<skein_client::PairResponse, PairError> {
    tokio::time::timeout(WAIT, pair(&net.host_port(), key_hash, code, name))
        .await
        .expect("pair did not finish in time")
}

async fn pair_ok(net: &Net, code: &str, name: Option<&str>) -> skein_client::PairResponse {
    match pair_with(net, &net.key_hash, code, name).await {
        Ok(r) => r,
        Err(e) => panic!("pairing failed: {e}"),
    }
}

async fn pair_err(net: &Net, key_hash: &str, code: &str, name: Option<&str>) -> PairError {
    match pair_with(net, key_hash, code, name).await {
        Ok(_) => panic!("the pairing was accepted"),
        Err(e) => e,
    }
}

async fn connects(net: &Net, token: &str) -> Client {
    let endpoint = Endpoint::Remote(RemoteEndpoint {
        addr: net.host_port(),
        key_hash: net.key_hash.clone(),
        token: token.to_owned(),
    });
    let hello = Hello::new(ClientKind::App, vec![]);
    match tokio::time::timeout(WAIT, Client::connect(&endpoint, hello))
        .await
        .unwrap()
    {
        Ok(c) => c,
        Err(e) => panic!("the paired token did not connect: {e}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_right_code_pairs_and_the_token_then_connects() {
    let net = start(link(), no_lockout()).await;
    let code = net.open_pairing(None);
    let paired = pair_ok(&net, &code, Some("my laptop")).await;
    assert_eq!(paired.daemon_id, "daemon-under-test");
    assert_eq!(paired.host_name, "host-under-test");
    let row = net
        .devices
        .list()
        .unwrap()
        .into_iter()
        .find(|d| d.id == paired.device_id)
        .expect("the device is stored");
    assert_eq!(row.name, "my laptop");
    let client = connects(&net, &paired.token).await;
    assert_eq!(client.daemon_id(), paired.daemon_id);
    assert_eq!(
        client
            .request(Request::Fs(skein_proto::request::FsRequest::ReadFileText {
                path: "p".into()
            }))
            .await,
        Ok(Reply::Json(json!("pong")))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_code_is_refused() {
    let net = start(link(), no_lockout()).await;
    let _code = net.open_pairing(None);
    let err = pair_err(&net, &net.key_hash, "not-the-code", None).await;
    assert!(matches!(err, PairError::Refused), "{err:?}");
    assert_eq!(net.devices.list().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invalid_device_name_is_reported_and_a_retry_with_a_good_one_pairs() {
    let net = start(link(), no_lockout()).await;
    // The host gave no name, so the client's counts.
    let code = net.open_pairing(None);
    let err = pair_err(&net, &net.key_hash, &code, Some("tab\there")).await;
    assert!(matches!(err, PairError::InvalidName), "{err:?}");
    assert_eq!(net.devices.list().unwrap().len(), 0);
    let paired = pair_ok(&net, &code, Some("fine")).await;
    connects(&net, &paired.token).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_key_hash_fails_before_the_code_is_sent_and_leaves_the_pairing_open() {
    let net = start(link(), no_lockout()).await;
    let code = net.open_pairing(None);
    let other = "cd".repeat(32);
    assert_ne!(other, net.key_hash);
    let err = pair_err(&net, &other, &code, None).await;
    assert!(matches!(err, PairError::KeyMismatch), "{err:?}");
    assert_eq!(net.devices.list().unwrap().len(), 0);
    // Still unspent: the right hash and the same code pair.
    let paired = pair_ok(&net, &code, None).await;
    connects(&net, &paired.token).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_refusal_the_next_call_is_rate_limited_with_a_retry_after() {
    let limits = NetLimits {
        rate_base_delay: Duration::from_secs(30),
        rate_max_delay: Duration::from_secs(60),
        ..NetLimits::default()
    };
    let net = start(link(), limits).await;
    let code = net.open_pairing(None);
    let err = pair_err(&net, &net.key_hash, "wrong", None).await;
    assert!(matches!(err, PairError::Refused), "{err:?}");
    // Even the right code is locked out now.
    match pair_err(&net, &net.key_hash, &code, None).await {
        PairError::RateLimited {
            retry_after: Some(d),
        } => {
            assert!(d >= Duration::from_secs(1), "{d:?}");
            assert!(d <= Duration::from_secs(30), "{d:?}");
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert_eq!(net.devices.list().unwrap().len(), 0);
}
