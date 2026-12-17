//! The per-address share of the unauthenticated places (#979). Every test
//! connection comes from 127.0.0.1, so they all draw on one share.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_proto::Reply;
use tokio_tungstenite::tungstenite;

use super::super::NetLimits;
use super::support::{Net, RemoteLink, start};
use super::support_ws::{Ws, try_ws};
use crate::transport::tests::support::{FakeLink, within};

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn limits(per_address: usize) -> NetLimits {
    NetLimits {
        max_unauthenticated_per_address: per_address,
        tls_handshake_timeout: Duration::from_secs(60),
        http_header_timeout: Duration::from_secs(60),
        ..NetLimits::default()
    }
}

/// Polls until the token upgrades. A connection the server closes for want of
/// a place is retried; an HTTP refusal (a 401 or 429) is a failure. The wait
/// only guards against hanging.
async fn until_upgrades(net: &Net, token: &str) -> Ws {
    Box::pin(within("a new connection is accepted", async {
        loop {
            match try_ws(net, token).await {
                Ok(ws) => return ws,
                Err(tungstenite::Error::Http(response)) => {
                    panic!("refused with {}", response.status())
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    }))
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_over_the_address_share_is_closed_and_a_freed_place_is_reused() {
    let net = start(link(), limits(2)).await;
    let (_, token) = net.pair();
    let first = net.tls().await;
    let second = net.tls().await;
    // Both handshakes finished, so the server has counted both. The third is
    // closed unanswered: its handshake fails.
    let third = within("the refusal", net.try_tls()).await;
    assert!(third.is_err(), "a third connection got a handshake");

    drop(first);
    let mut ws = Box::pin(until_upgrades(&net, &token)).await;
    ws.close(None).await.unwrap();
    drop(second);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authenticated_connection_does_not_count_against_the_share() {
    let net = start(link(), limits(1)).await;
    let (_, token) = net.pair();
    let first = try_ws(&net, &token).await.expect("first upgrades");
    // The share is one and `first` is open, yet a second gets in.
    let second = try_ws(&net, &token).await.expect("second upgrades");
    drop((first, second));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_refusal_is_not_a_rate_limit_failure() {
    // The default delays: a counted failure would lock the address out.
    let net = start(link(), limits(1)).await;
    let (_, token) = net.pair();
    let held = net.tls().await;
    let refused = within("the refusal", net.try_tls()).await;
    assert!(refused.is_err(), "a second connection got a handshake");
    drop(held);
    // Retries only past closed connections; the first answer must be a 101,
    // never a 429.
    let mut ws = Box::pin(until_upgrades(&net, &token)).await;
    ws.close(None).await.unwrap();
}
