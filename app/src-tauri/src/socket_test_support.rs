//! Shared fixtures for the socket link and event forwarding tests (#796): a
//! real `SocketServer` over a throwaway endpoint, serving a fake daemon that
//! keeps the streams it is handed, plus recording client-side sinks.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_client::Client;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::event_seq::SeqEventSink;
use skein_daemon::event_sink::EventSink;
use skein_daemon::stream_sink::StreamSink;
use skein_daemon::transport::{DaemonLink, HelloInfo, SocketServer};
use skein_proto::Response;
use skein_proto::request::{
    FsRequest, GitRequest, HarnessEventsRequest, Reply, Request, RunnerRequest,
};
use skein_proto::wire::{ClientKind, Endpoint, Hello};

/// How long a test waits for a condition before failing.
const WAIT: Duration = Duration::from_secs(10);

/// Polls `cond` every few milliseconds until it holds.
pub(crate) async fn wait_until(what: &str, cond: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !cond() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[cfg(windows)]
fn endpoint() -> (Endpoint, ()) {
    use std::sync::atomic::AtomicU32;

    static N: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        r"\\.\pipe\skein-socket-link-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    (Endpoint::Pipe(name), ())
}

#[cfg(unix)]
fn endpoint() -> (Endpoint, tempfile::TempDir) {
    let dir = tempfile::Builder::new().prefix("sk").tempdir().unwrap();
    (Endpoint::Socket(dir.path().join("run").join("s.sock")), dir)
}

/// An event sink that drops everything (the `SeqEventSink`'s inner sink).
pub(crate) struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

/// The daemon side of a test: answers a fixed value, records which entry point
/// a request used, and keeps the stream it was handed.
pub(crate) struct FakeDaemon {
    answer: Value,
    hang: AtomicBool,
    calls: Mutex<Vec<&'static str>>,
    streams: Mutex<Vec<ClientStream>>,
}

impl FakeDaemon {
    pub(crate) fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().clone()
    }

    /// The oldest stream the daemon was handed and not yet taken.
    pub(crate) fn take_stream(&self) -> ClientStream {
        let mut streams = self.streams.lock();
        assert!(!streams.is_empty(), "the daemon was handed no stream");
        streams.remove(0)
    }

    /// From now on `request` never answers.
    pub(crate) fn hang_requests(&self) {
        self.hang.store(true, Ordering::SeqCst);
    }

    #[allow(clippy::unnecessary_wraps, reason = "the shape of a Response")]
    fn record(&self, call: &'static str, stream: Option<ClientStream>) -> Response {
        self.calls.lock().push(call);
        if let Some(stream) = stream {
            self.streams.lock().push(stream);
        }
        Ok(Reply::Json(self.answer.clone()))
    }
}

impl DaemonLink for FakeDaemon {
    fn request(
        &self,
        _: Request,
        stream: Option<ClientStream>,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        let response = self.record("request", stream);
        let hang = self.hang.load(Ordering::SeqCst);
        Box::pin(async move {
            if hang {
                std::future::pending::<()>().await;
            }
            response
        })
    }

    fn request_now(&self, _: Request, stream: Option<ClientStream>) -> Response {
        self.record("request_now", stream)
    }
}

/// A real socket server on its own runtime, so dropping it really ends every
/// connection (a connection task outlives an aborted `serve`).
pub(crate) struct TestServer {
    pub(crate) endpoint: Endpoint,
    pub(crate) daemon: Arc<FakeDaemon>,
    pub(crate) events: Arc<SeqEventSink>,
    runtime: Option<tokio::runtime::Runtime>,
    _keep: Box<dyn std::any::Any + Send>,
}

impl TestServer {
    pub(crate) fn start() -> Self {
        let (endpoint, keep) = endpoint();
        let daemon = Arc::new(FakeDaemon {
            answer: json!("pong"),
            hang: AtomicBool::new(false),
            calls: Mutex::new(Vec::new()),
            streams: Mutex::new(Vec::new()),
        });
        let events = SeqEventSink::new(Arc::new(NoEvents));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let info = HelloInfo {
            build: "test".to_owned(),
            daemon_id: "test-daemon".to_owned(),
            host_name: "test-host".to_owned(),
        };
        let guard = runtime.enter();
        let server = SocketServer::bind(
            &endpoint,
            Arc::clone(&daemon) as Arc<dyn DaemonLink>,
            info,
            Arc::clone(&events),
        )
        .unwrap();
        runtime.spawn(server.serve());
        drop(guard);
        Self {
            endpoint,
            daemon,
            events,
            runtime: Some(runtime),
            _keep: Box::new(keep),
        }
    }

    pub(crate) async fn connect(&self) -> Client {
        Client::connect(&self.endpoint, Hello::new(ClientKind::App, vec![]))
            .await
            .unwrap()
    }

    /// Ends the server and every connection to it.
    pub(crate) fn kill(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A client-side sink that records what it is sent.
pub(crate) struct Recording<T> {
    items: Arc<Mutex<Vec<T>>>,
    fail: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
}

/// The test's view of a [`Recording`] that was moved into a stream.
pub(crate) struct Probe<T> {
    items: Arc<Mutex<Vec<T>>>,
    fail: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
}

pub(crate) fn recording<T>() -> (Recording<T>, Probe<T>) {
    let items = Arc::new(Mutex::new(Vec::new()));
    let fail = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    (
        Recording {
            items: Arc::clone(&items),
            fail: Arc::clone(&fail),
            dropped: Arc::clone(&dropped),
        },
        Probe {
            items,
            fail,
            dropped,
        },
    )
}

impl<T: Send + 'static> StreamSink<T> for Recording<T> {
    fn send(&self, item: T) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("sink refused".to_owned());
        }
        self.items.lock().push(item);
        Ok(())
    }
}

impl<T> Drop for Recording<T> {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl<T: Clone> Probe<T> {
    pub(crate) fn items(&self) -> Vec<T> {
        self.items.lock().clone()
    }

    pub(crate) fn len(&self) -> usize {
        self.items.lock().len()
    }

    /// From now on the sink answers every send with an error.
    pub(crate) fn refuse(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }

    /// The sink itself has been dropped (the forwarder ended).
    pub(crate) fn is_dropped(&self) -> bool {
        self.dropped.load(Ordering::SeqCst)
    }

    pub(crate) async fn wait_len(&self, n: usize) {
        wait_until("stream items", || self.len() >= n).await;
    }
}

pub(crate) fn read_request() -> Request {
    Request::Fs(FsRequest::ReadFileText { path: "p".into() })
}

pub(crate) fn ensure_running() -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".into(),
        harness_id: "h".into(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
    })
}

pub(crate) fn watch_start() -> Request {
    Request::Git(GitRequest::WatchStart {
        path: "p".into(),
        skip_ignored: None,
    })
}

pub(crate) fn claude_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::ClaudeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        session_id: "s".into(),
        cwd: "c".into(),
        fresh_process: true,
    })
}

pub(crate) fn opencode_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::OpencodeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        cwd: "c".into(),
        port: 1,
        session_id: None,
        sidecar_generation: None,
    })
}
