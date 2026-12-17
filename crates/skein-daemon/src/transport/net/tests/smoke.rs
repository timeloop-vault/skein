//! Smoke tests of the network listener (#978): a good token reaches the
//! protocol, a bad or missing one is answered 401 and never the handler.

use std::time::Duration;

use serde_json::json;
use skein_proto::request::FsRequest;
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::support::no_lockout;
use super::support::{RemoteLink, refused_status, start};
use crate::dispatch::ConnectionOrigin;
use crate::transport::tests::support::{
    FakeLink, raw_handshake, read_response, within, write_request,
};

fn ping() -> Request {
    Request::Fs(FsRequest::ReadFileText { path: "p".into() })
}

fn link() -> std::sync::Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_good_token_upgrades_and_a_request_round_trips_as_remote() {
    let mut net = start(link(), NetLimits::default()).await;
    let (device_id, token) = net.pair();
    let mut raw = net.raw(&token).await;
    raw_handshake(&mut raw).await;
    write_request(&mut raw, 1, &ping()).await;
    let (channel, response) = read_response(&mut raw).await;
    assert_eq!(channel, 1);
    assert_eq!(response, Ok(Reply::Json(json!("pong"))));
    {
        let contexts = net.link.contexts.lock();
        assert_eq!(contexts.len(), 1);
        assert_eq!(contexts[0].origin, ConnectionOrigin::Remote { device_id });
    }
    net.stop();
    within("shutdown", &mut net.task).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_or_missing_token_gets_401_and_never_reaches_the_handler() {
    let net = start(link(), no_lockout()).await;
    let (_, token) = net.pair();
    let wrong = format!("{token}x");
    for presented in [Some(wrong.as_str()), None, Some("")] {
        let err = within("handshake", net.ws(presented)).await.unwrap_err();
        assert_eq!(refused_status(&err), 401, "{presented:?}");
    }
    assert_eq!(net.link.calls(), 0);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(net.link.calls(), 0);
}
