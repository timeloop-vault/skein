//! The connection's id reaches the handler with every request, and the
//! handler hears when the connection closes (#983).

use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use serde_json::json;
use skein_proto::request::PhaseRequest;
use skein_proto::wire::{ClientKind, Hello};
use skein_proto::{Reply, Request, Response};

use super::support::{connect, serve, within};
use crate::dispatch::ClientStream;
use crate::transport::DaemonLink;

#[derive(Default)]
struct Recorder {
    requests: Mutex<Vec<u64>>,
    /// Ids seen on the non-yielding (`RequestNow`) path.
    now_requests: Mutex<Vec<u64>>,
    closed: Mutex<Vec<u64>>,
}

impl DaemonLink for Recorder {
    fn request(&self, _: Request, _: Option<ClientStream>) -> BoxFuture<'static, Response> {
        async { Err("no client id".to_owned()) }.boxed()
    }

    fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
        Err("no client id".to_owned())
    }

    fn request_from(
        &self,
        client: u64,
        _: Request,
        _: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.requests.lock().push(client);
        async { Ok(Reply::Json(json!(null))) }.boxed()
    }

    fn request_now_from(&self, client: u64, _: Request, _: Option<ClientStream>) -> Response {
        self.now_requests.lock().push(client);
        Ok(Reply::Json(json!(null)))
    }

    fn client_closed(&self, client: u64) {
        self.closed.lock().push(client);
    }
}

fn mute() -> Request {
    Request::Phase(PhaseRequest::Input {
        harness_id: "h".into(),
        input: json!({"kind": "muteInducedOutput"}),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn each_connection_has_its_own_stable_id_and_its_close_is_reported_once() {
    let link = Arc::new(Recorder::default());
    let s = serve(link.clone());
    let a = connect(s.endpoint()).await;
    let b = skein_client::Client::connect(s.endpoint(), Hello::new(ClientKind::Tray, vec![]))
        .await
        .unwrap();
    for client in [&a, &b, &a, &b] {
        within("phase input", client.request(mute())).await.unwrap();
    }
    let seen = link.requests.lock().clone();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[0], seen[2], "a's id is stable");
    assert_eq!(seen[1], seen[3], "b's id is stable");
    assert_ne!(seen[0], seen[1], "two connections, two ids");
    assert!(link.closed.lock().is_empty());

    // A RequestNow frame carries the same connection's id.
    within("now input", a.request_ordered(mute()))
        .await
        .unwrap();
    within("now input b", b.request_ordered(mute()))
        .await
        .unwrap();
    assert_eq!(*link.now_requests.lock(), vec![seen[0], seen[1]]);

    drop(a);
    for _ in 0..200 {
        if !link.closed.lock().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*link.closed.lock(), vec![seen[0]]);

    // b is still served, and the close of a is not repeated.
    within("b after a left", b.request(mute())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(*link.closed.lock(), vec![seen[0]]);
}
