//! `SocketLink` over a real socket: plain requests, the local stream
//! refusals and `request_now`. Streams are in `streams`, connection loss in
//! `loss`.

mod loss;
mod streams;

use std::sync::Arc;

use serde_json::json;
use skein_proto::request::Reply;

use super::*;
use crate::socket_test_support::{
    TestServer, claude_attach, ensure_running, read_request, recording, watch_start,
};

pub(super) async fn link_to(server: &TestServer) -> Arc<SocketLink> {
    let client = server.connect().await;
    Arc::new(SocketLink::new(
        client,
        tokio::runtime::Handle::current(),
        Arc::default(),
    ))
}

#[allow(clippy::unnecessary_wraps, reason = "the shape of a Response")]
fn pong() -> Response {
    Ok(Reply::Json(json!("pong")))
}

fn unit_stream() -> ClientStream {
    ClientStream::Unit(Box::new(recording::<()>().0))
}

fn pty_stream() -> ClientStream {
    ClientStream::Pty(Box::new(recording().0))
}

/// Runs the sync entry point off the async workers, as a sync command would.
async fn now(link: &Arc<SocketLink>, request: Request, stream: Option<ClientStream>) -> Response {
    let link = Arc::clone(link);
    tokio::task::spawn_blocking(move || link.request_now(request, stream))
        .await
        .unwrap()
}

#[tokio::test]
async fn socket_link_round_trips_and_refuses_stream_mismatches() {
    let server = TestServer::start();
    let link = link_to(&server).await;

    assert_eq!(link.request(read_request(), None).await, pong());

    let err = link
        .request(read_request(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert!(err.contains("fs") && err.contains("does not take"), "{err}");
}

#[tokio::test]
async fn refusals_send_nothing_to_the_daemon() {
    let server = TestServer::start();
    let link = link_to(&server).await;

    let err = link.request(ensure_running(), None).await.unwrap_err();
    assert_eq!(err, "runner.ensureRunning needs a stream");

    let err = link
        .request(read_request(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert_eq!(err, "fs.readFileText does not take a stream");

    let err = link
        .request(ensure_running(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert!(
        err.starts_with("runner.ensureRunning opens a Pty stream, not a Unit"),
        "{err}"
    );
    let err = link
        .request(claude_attach(), Some(pty_stream()))
        .await
        .unwrap_err();
    assert!(err.contains("Claude") && err.contains("Pty"), "{err}");

    // Requests reach the daemon in order, so a good one proves the refused
    // ones were never sent.
    assert_eq!(link.request(read_request(), None).await, pong());
    assert_eq!(server.daemon.calls(), vec!["request"]);
}

#[tokio::test]
async fn request_now_refuses_the_same_mismatches_locally() {
    let server = TestServer::start();
    let link = link_to(&server).await;

    let err = now(&link, ensure_running(), None).await.unwrap_err();
    assert_eq!(err, "runner.ensureRunning needs a stream");

    let err = now(&link, read_request(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert_eq!(err, "fs.readFileText does not take a stream");

    let err = now(&link, ensure_running(), Some(unit_stream()))
        .await
        .unwrap_err();
    assert!(
        err.starts_with("runner.ensureRunning opens a Pty stream, not a Unit"),
        "{err}"
    );

    assert_eq!(now(&link, read_request(), None).await, pong());
    assert_eq!(server.daemon.calls(), vec!["request_now"]);
}

#[tokio::test]
async fn request_now_without_a_stream_reaches_the_daemons_request_now() {
    let server = TestServer::start();
    let link = link_to(&server).await;

    assert_eq!(now(&link, read_request(), None).await, pong());
    assert_eq!(server.daemon.calls(), vec!["request_now"]);
}

#[tokio::test]
async fn request_ordered_queues_a_request_now_frame_and_yields_the_reply() {
    let server = TestServer::start();
    let link = link_to(&server).await;

    let first = link.request_ordered(read_request());
    let second = link.request_ordered(read_request());
    assert_eq!(first.await, pong());
    assert_eq!(second.await, pong());
    assert_eq!(server.daemon.calls(), vec!["request_now", "request_now"]);

    let err = link.request_ordered(ensure_running()).await.unwrap_err();
    assert_eq!(err, "runner.ensureRunning needs a stream");
}

#[tokio::test]
async fn request_now_with_a_unit_stream_answers_then_delivers_ticks() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<()>();

    let response = now(
        &link,
        watch_start(),
        Some(ClientStream::Unit(Box::new(sink))),
    )
    .await;
    assert_eq!(response, pong());
    assert_eq!(server.daemon.calls(), vec!["request_now"]);

    let ClientStream::Unit(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink.send(()).unwrap();
    daemon_sink.send(()).unwrap();
    probe.wait_len(2).await;
}
