//! Closing the server with `serve_until` (#798): what a client sees, and that
//! a stuck or silent client cannot hold the close open past its bound.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::json;
use skein_proto::streams::PtyEvent;
use skein_proto::{Reply, Request, Response};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::support::{
    FakeLink, TestEndpoint, connect, events, info, test_endpoint, within, write_request,
};
use super::support_streams::{StreamLink, ensure_running, frame, plain, raw_session};
use crate::dispatch::ClientStream;
use crate::transport::{DaemonLink, SocketServer};

/// Far above the 2 s flush bound plus its 0.5 s backstop, far below `LIMIT`.
const BOUND: Duration = Duration::from_secs(4);

/// A server run by `serve_until`, stopped by [`Running::stop`].
struct Running {
    ep: TestEndpoint,
    task: JoinHandle<()>,
    trigger: Arc<Notify>,
}

impl Running {
    fn stop(&self) {
        self.trigger.notify_one();
    }

    /// Stops the server and waits for `serve_until`; returns how long it took.
    async fn stop_and_wait(&mut self) -> Duration {
        let start = Instant::now();
        self.stop();
        within("serve_until returns", &mut self.task).await.unwrap();
        start.elapsed()
    }
}

fn run(link: Arc<dyn DaemonLink>) -> Running {
    run_with(link, None, Arc::new(Notify::new()))
}

fn run_with(link: Arc<dyn DaemonLink>, cap: Option<usize>, trigger: Arc<Notify>) -> Running {
    let ep = test_endpoint();
    let mut server = SocketServer::bind(&ep.endpoint, link, info(), events()).unwrap();
    if let Some(cap) = cap {
        server = server.with_backlog_cap(cap);
    }
    let wait = Arc::clone(&trigger);
    let task = tokio::spawn(async move { server.serve_until(wait.notified()).await });
    Running { ep, task, trigger }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Answers `"bye"` and asks the server to stop while handling the request.
struct StoppingLink {
    trigger: Arc<Notify>,
}

impl DaemonLink for StoppingLink {
    fn request(
        &self,
        _request: Request,
        _stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.trigger.notify_one();
        async { Ok(Reply::Json(json!("bye"))) }.boxed()
    }

    fn request_now(&self, _request: Request, _stream: Option<ClientStream>) -> Response {
        Err("not used".to_owned())
    }
}

/// Never answers.
struct HangingLink;

impl DaemonLink for HangingLink {
    fn request(
        &self,
        _request: Request,
        _stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        futures_util::future::pending().boxed()
    }

    fn request_now(&self, _request: Request, _stream: Option<ClientStream>) -> Response {
        Err("not used".to_owned())
    }
}

#[tokio::test]
async fn serve_until_returns_when_shutdown_resolves_with_no_client() {
    let mut s = run(FakeLink::answering(Ok(Reply::Json(json!(null)))));
    let took = s.stop_and_wait().await;
    assert!(took < BOUND, "took {took:?}");
}

#[tokio::test]
async fn an_idle_client_sees_the_connection_close() {
    let mut s = run(FakeLink::answering(Ok(Reply::Json(json!(null)))));
    let client = connect(&s.ep.endpoint).await;
    assert!(within("request", client.request(plain())).await.is_ok());

    let took = s.stop_and_wait().await;
    assert!(took < BOUND, "took {took:?}");
    within("client sees the close", client.closed()).await;
    assert!(within("request", client.request(plain())).await.is_err());
}

#[tokio::test]
async fn a_reply_queued_as_shutdown_starts_still_reaches_the_client() {
    let trigger = Arc::new(Notify::new());
    let link = Arc::new(StoppingLink {
        trigger: Arc::clone(&trigger),
    });
    let mut s = run_with(link, None, trigger);
    let client = connect(&s.ep.endpoint).await;

    let answer = within("reply", client.request(plain())).await;
    assert_eq!(answer, Ok(Reply::Json(json!("bye"))));
    within("serve_until returns", &mut s.task).await.unwrap();
    within("client sees the close", client.closed()).await;
}

#[tokio::test]
async fn a_request_that_finishes_within_the_bound_gets_its_reply() {
    let link = FakeLink::new(|_| {
        (
            Duration::from_millis(600),
            Ok(Reply::Json(json!("late but whole"))),
        )
    });
    let mut s = run(link.clone());
    let client = connect(&s.ep.endpoint).await;
    let pending = client.request(plain());
    super::support_streams::eventually("the handler has it", || !link.seen.lock().is_empty()).await;

    let took = s.stop_and_wait().await;
    assert!(took < BOUND, "took {took:?}");
    assert_eq!(
        within("reply", pending).await,
        Ok(Reply::Json(json!("late but whole")))
    );
    within("client sees the close", client.closed()).await;
}

#[tokio::test]
async fn a_request_that_never_finishes_does_not_hold_serve_until_open() {
    let mut s = run(Arc::new(HangingLink));
    let client = connect(&s.ep.endpoint).await;
    let pending = client.request(plain());
    // Let the request reach the handler.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let took = s.stop_and_wait().await;
    assert!(took < BOUND, "took {took:?}");
    assert!(within("answer", pending).await.is_err());
    within("client sees the close", client.closed()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_stopped_reading_does_not_hold_serve_until_open() {
    let link = StreamLink::new();
    // No backlog cap: the queue must stay open so the writer, not the cap,
    // is what blocks.
    let mut s = run_with(link.clone(), Some(usize::MAX), Arc::new(Notify::new()));
    let mut raw = raw_session(&s.ep.endpoint).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    frame(&mut raw).await;
    let sink = link.pty().await;

    // `raw` reads nothing from here on; enough queued to fill any OS buffer.
    let chunk = "x".repeat(64 * 1024);
    for _ in 0..400 {
        sink.send(PtyEvent::Data {
            chunk: chunk.clone(),
        })
        .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;

    let took = s.stop_and_wait().await;
    assert!(took < BOUND, "took {took:?}");
    drop(raw);
}

#[tokio::test]
async fn after_shutdown_nobody_can_connect_and_a_fresh_server_can_bind() {
    let mut s = run(FakeLink::answering(Ok(Reply::Json(json!(null)))));
    let client = connect(&s.ep.endpoint).await;
    s.stop_and_wait().await;
    within("client sees the close", client.closed()).await;
    drop(client);

    let late = within(
        "late connect",
        skein_client::Client::connect(&s.ep.endpoint, super::support::app_hello()),
    )
    .await;
    assert!(late.is_err(), "connected to a closed server");

    #[cfg(unix)]
    {
        let skein_proto::wire::Endpoint::Socket(path) = &s.ep.endpoint else {
            panic!("not a socket")
        };
        assert!(!path.exists(), "the socket file is still there");
    }

    let again = SocketServer::bind(
        &s.ep.endpoint,
        FakeLink::answering(Ok(Reply::Json(json!("again")))),
        info(),
        events(),
    )
    .expect("the endpoint is free to bind again");
    let task = tokio::spawn(again.serve());
    let client = connect(&s.ep.endpoint).await;
    assert_eq!(
        within("request", client.request(plain())).await,
        Ok(Reply::Json(json!("again")))
    );
    task.abort();
}
