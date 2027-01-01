//! The daemon's calls to socket clients (#797), end to end: a real named pipe
//! or Unix socket, real `skein_client::Client`s with chosen hellos, the
//! router's own asking functions.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use skein_client::Client;
use skein_proto::request::RoomsRequest;
use skein_proto::wire::{Capability, ClientCall, ClientKind, Hello};
use skein_proto::{Reply, Request, Response};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::support::{FakeLink, Served, serve_with_clients, test_endpoint, within};
use crate::agent_api::client::{Rect, Shot, WebviewCapture};
use crate::client_router::tests::support::{FakeLocal, png, router};
use crate::client_router::{ClientRouter, NO_WEBVIEW, all_answers, first_success};

const ASK: Duration = Duration::from_secs(30);

struct Rig {
    router: Arc<ClientRouter>,
    server: Served,
}

fn rig() -> Rig {
    let router = router(&FakeLocal::new(false));
    let server = serve_with_clients(
        test_endpoint(),
        FakeLink::answering(Ok(Reply::Json(Value::Null))),
        Arc::clone(&router),
    );
    Rig { router, server }
}

/// A connected client and what it was asked.
struct Peer {
    _client: Client,
    seen: Arc<parking_lot::Mutex<Vec<ClientCall>>>,
    task: JoinHandle<()>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Connects with `kind` and `caps`, answers every call with `answer`, and
/// waits until the daemon has registered it: a request round trip proves the
/// connection's read loop, which registers first, is running.
async fn connect_peer(
    rig: &Rig,
    kind: ClientKind,
    caps: &[Capability],
    answer: impl Fn(&ClientCall) -> Response + Send + 'static,
) -> Peer {
    let client = within(
        "connect",
        Client::connect(rig.server.endpoint(), Hello::new(kind, caps.to_vec())),
    )
    .await
    .unwrap();
    let mut calls = client.take_calls().expect("the call receiver");
    let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let task = tokio::spawn(async move {
        while let Some(incoming) = calls.recv().await {
            log.lock().push(incoming.call.clone());
            let response = answer(&incoming.call);
            incoming.reply(response);
        }
    });
    let flush = Request::Rooms(RoomsRequest::Flush);
    within("registered", client.request(flush)).await.unwrap();
    Peer {
        _client: client,
        seen,
        task,
    }
}

#[allow(clippy::unnecessary_wraps)] // the answer closures return a Response
fn ok(value: Value) -> Response {
    Ok(Reply::Json(value))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_design_client_answers_a_design_ask() {
    let rig = rig();
    let peer = connect_peer(&rig, ClientKind::App, &[Capability::Design], |_| {
        ok(json!({"state": "ready"}))
    })
    .await;

    let legs = rig
        .router
        .peer_legs(Capability::Design, "design.state", &json!({"a": 1}), ASK);
    let answer = within("ask", first_success(legs)).await;
    assert_eq!(answer, Ok(json!({"state": "ready"})));
    assert!(rig.router.has_local_view_client());
    let seen = peer.seen.lock();
    assert_eq!(seen.len(), 1);
    assert!(
        matches!(&seen[0], ClientCall::Agent { kind, args, .. }
            if kind == "design.state" && args == &json!({"a": 1})),
        "{:?}",
        seen[0]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tray_with_no_capabilities_is_never_called() {
    let rig = rig();
    let tray = connect_peer(&rig, ClientKind::Tray, &[], |_| ok(json!("never"))).await;

    for cap in [Capability::Design, Capability::FilesDirty] {
        let legs = rig.router.peer_legs(cap, "x.y", &Value::Null, ASK);
        assert_eq!(
            within("ask", first_success(legs)).await,
            Err(NO_WEBVIEW.to_owned())
        );
    }
    let (tx, rx) = oneshot::channel();
    let started = rig.router.capture(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        1.0,
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    assert!(started.is_err(), "no client can capture: {started:?}");
    drop(rx);

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(tray.seen.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_files_dirty_client_is_not_asked_a_design_question() {
    let rig = rig();
    let peer = connect_peer(&rig, ClientKind::App, &[Capability::FilesDirty], |_| {
        ok(json!([]))
    })
    .await;

    let legs = rig
        .router
        .peer_legs(Capability::Design, "design.state", &Value::Null, ASK);
    assert_eq!(
        within("ask", first_success(legs)).await,
        Err(NO_WEBVIEW.to_owned())
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(peer.seen.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn files_dirty_collects_every_capable_clients_answer_and_one_error_fails_all() {
    let rig = rig();
    let first = connect_peer(&rig, ClientKind::App, &[Capability::FilesDirty], |_| {
        ok(json!(["a.txt"]))
    })
    .await;
    let second = connect_peer(&rig, ClientKind::App, &[Capability::FilesDirty], |_| {
        ok(json!(["b.txt"]))
    })
    .await;

    let legs = rig
        .router
        .peer_legs(Capability::FilesDirty, "files.dirty", &Value::Null, ASK);
    assert_eq!(legs.len(), 2);
    assert_eq!(
        within("ask", all_answers(legs)).await,
        Ok(vec![json!(["a.txt"]), json!(["b.txt"])])
    );
    drop((first, second));

    let rig = self::rig();
    let _good = connect_peer(&rig, ClientKind::App, &[Capability::FilesDirty], |_| {
        ok(json!([]))
    })
    .await;
    let _bad = connect_peer(&rig, ClientKind::App, &[Capability::FilesDirty], |_| {
        Err("buffers are locked".to_owned())
    })
    .await;
    let legs = rig
        .router
        .peer_legs(Capability::FilesDirty, "files.dirty", &Value::Null, ASK);
    let err = within("ask", all_answers(legs)).await.unwrap_err();
    assert!(err.contains("buffers are locked"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_disconnects_mid_call_fails_the_ask_promptly() {
    let rig = rig();
    let client = within(
        "connect",
        Client::connect(
            rig.server.endpoint(),
            Hello::new(ClientKind::App, vec![Capability::Design]),
        ),
    )
    .await
    .unwrap();
    let mut calls = client.take_calls().unwrap();
    let flush = Request::Rooms(RoomsRequest::Flush);
    within("registered", client.request(flush)).await.unwrap();

    let legs = rig
        .router
        .peer_legs(Capability::Design, "design.state", &Value::Null, ASK);
    let ask = tokio::spawn(first_success(legs));
    let incoming = within("call", calls.recv()).await.expect("the call");
    let started = Instant::now();
    drop(incoming);
    drop(calls);
    drop(client);

    let result = within("ask", ask).await.unwrap();
    let message = result.unwrap_err();
    assert!(
        message.contains("disconnected") || message.contains("dropped the call"),
        "{message}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );

    // The daemon still serves a new connection, and the gone peer is no
    // longer routed to.
    let again = connect_peer(&rig, ClientKind::App, &[Capability::Design], |_| {
        ok(json!(1))
    })
    .await;
    let legs = rig
        .router
        .peer_legs(Capability::Design, "design.state", &Value::Null, ASK);
    assert_eq!(legs.len(), 1);
    assert_eq!(within("ask", first_success(legs)).await, Ok(json!(1)));
    drop(again);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_capture_client_answers_with_a_png() {
    let rig = rig();
    let _peer = connect_peer(&rig, ClientKind::App, &[Capability::Capture], |call| {
        assert!(matches!(call, ClientCall::Capture { .. }), "{call:?}");
        Ok(Reply::Bytes(png(640, 480)))
    })
    .await;

    let (tx, rx) = oneshot::channel();
    rig.router
        .capture(
            Rect {
                x: 1.0,
                y: 2.0,
                width: 640.0,
                height: 480.0,
            },
            1.0,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        )
        .unwrap();
    let shot: Shot = within("capture", rx).await.unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (640, 480));
    assert_eq!(shot.png, png(640, 480));
}
