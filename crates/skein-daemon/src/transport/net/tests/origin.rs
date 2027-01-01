//! What the handler learns about a network connection (#978, D9): the device.

use std::sync::Arc;

use serde_json::json;
use skein_proto::request::{DevicesRequest, FsRequest};
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::peer_support::rig;
use super::support::{RemoteLink, start, start_with};
use super::support_ws::FrameWs;
use crate::dispatch::ConnectionOrigin;
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

fn read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

#[tokio::test(flavor = "multi_thread")]
async fn each_connection_reaches_the_handler_as_its_own_device() {
    let link = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))));
    let net = start(link, NetLimits::default()).await;
    let (id_a, token_a) = net.pair();
    let (id_b, token_b) = net.pair();
    assert_ne!(id_a, id_b);
    let mut a = FrameWs::hello(&net, &token_a).await;
    let mut b = FrameWs::hello(&net, &token_b).await;
    a.send(super::support_ws::request_bytes(1, &read("a")))
        .await;
    assert!(a.response().await.1.is_ok());
    b.send(super::support_ws::request_bytes(1, &read("b")))
        .await;
    assert!(b.response().await.1.is_ok());
    a.send(super::support_ws::request_bytes(2, &read("a2")))
        .await;
    assert!(a.response().await.1.is_ok());
    let seen = net.link.inner.seen.lock().clone();
    let contexts = net.link.contexts.lock().clone();
    assert_eq!(contexts.len(), 3);
    let origin_of = |path: &str| {
        let want = serde_json::to_value(read(path)).unwrap();
        let i = seen
            .iter()
            .position(|r| serde_json::to_value(r).unwrap() == want)
            .unwrap();
        contexts[i].origin.clone()
    };
    assert_eq!(
        origin_of("a"),
        ConnectionOrigin::Remote {
            device_id: id_a.clone()
        }
    );
    assert_eq!(origin_of("b"), ConnectionOrigin::Remote { device_id: id_b });
    assert_eq!(
        origin_of("a2"),
        ConnectionOrigin::Remote { device_id: id_a }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn open_pairing_over_the_network_is_refused_local_only_by_the_real_dispatcher() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let handler = Arc::new(InProcessLink::new(dispatcher));
    let placeholder = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!(null)))));
    let net = start_with(handler, placeholder, NetLimits::default()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    let open = Request::Devices(DevicesRequest::OpenPairing {
        name: None,
        expires_in_secs: None,
    });
    c.send(super::support_ws::request_bytes(1, &open)).await;
    let (channel, response) = c.response().await;
    assert_eq!(channel, 1);
    assert_eq!(response, Err("local_only".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_over_the_network_is_not_a_local_view() {
    let rig = rig().await;
    let (_, token) = rig.net.pair();
    // The hello says `app`; the transport says where it came from.
    let mut c = FrameWs::hello(&rig.net, &token).await;
    c.send(super::support_ws::request_bytes(1, &read("a")))
        .await;
    assert!(c.response().await.1.is_ok());
    assert!(rig.router.has_view_client());
    assert!(!rig.router.has_local_view_client());
}
