//! The connection origin reaches the dispatcher with every request (#978).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use serde_json::Value;
use skein_proto::request::{DevicesRequest, PeerRequest};
use skein_proto::{Reply, Request, Response};

use super::support::{read_response, serve_duplex, write_request};
use crate::dispatch::{ClientStream, ConnectionOrigin, RequestContext};
use crate::transport::{DaemonLink, InProcessLink};

fn open_pairing() -> Request {
    Request::Devices(DevicesRequest::OpenPairing {
        name: None,
        expires_in_secs: None,
    })
}

async fn open_pairing_over(origin: ConnectionOrigin) -> Response {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let (mut client, _task) = serve_duplex(Arc::new(InProcessLink::new(dispatcher)), origin).await;
    write_request(&mut client, 1, &open_pairing()).await;
    let (channel, response) = read_response(&mut client).await;
    assert_eq!(channel, 1);
    response
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_connection_is_refused_local_only_by_the_real_dispatcher() {
    let response = open_pairing_over(ConnectionOrigin::Remote {
        device_id: "dev-1".to_owned(),
    })
    .await;
    assert_eq!(response, Err("local_only".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_connection_is_not_refused_local_only() {
    let response = open_pairing_over(ConnectionOrigin::Local).await;
    assert_ne!(response, Err("local_only".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_is_refused_the_peer_group() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let link = Arc::new(InProcessLink::new(dispatcher));
    let (mut client, _task) = serve_duplex(link, ConnectionOrigin::Local).await;
    let request = Request::Peer(PeerRequest::ListRooms {});
    write_request(&mut client, 1, &request).await;
    assert_eq!(
        read_response(&mut client).await,
        (1, Err("peer_only".to_owned()))
    );
}

/// A link that knows nothing about origins and counts the local paths.
struct LocalOnlyLink {
    calls: AtomicUsize,
}

impl DaemonLink for LocalOnlyLink {
    fn request(&self, _: Request, _: Option<ClientStream>) -> BoxFuture<'static, Response> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::ready(Ok(Reply::Json(Value::Null))))
    }

    fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Reply::Json(Value::Null))
    }

    fn request_from(
        &self,
        _: u64,
        _: Request,
        _: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::ready(Ok(Reply::Json(Value::Null))))
    }

    fn request_now_from(&self, _: u64, _: Request, _: Option<ClientStream>) -> Response {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Reply::Json(Value::Null))
    }
}

#[tokio::test]
async fn the_default_impls_refuse_a_remote_context_without_running_the_local_path() {
    let link = LocalOnlyLink {
        calls: AtomicUsize::new(0),
    };
    let remote = || RequestContext::remote(Some(7), "dev-1".to_owned());
    let refused = Err("remote_unsupported".to_owned());

    assert_eq!(
        link.request_with(remote(), open_pairing(), None).await,
        refused
    );
    assert_eq!(
        link.request_now_with(remote(), open_pairing(), None),
        refused
    );
    assert_eq!(link.calls.load(Ordering::SeqCst), 0);

    // A local context still reaches the local path.
    let local = RequestContext::local(Some(7));
    assert!(
        link.request_with(local.clone(), open_pairing(), None)
            .await
            .is_ok()
    );
    assert!(link.request_now_with(local, open_pairing(), None).is_ok());
    assert_eq!(link.calls.load(Ordering::SeqCst), 2);
}
