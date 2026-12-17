//! Shared helpers of the socket server tests (#795): one endpoint per test,
//! a fake [`DaemonLink`], a raw OS stream and hand-written frames.

use std::future::Future;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::Value;
use skein_proto::wire::{
    ClientKind, Endpoint, FrameHeader, FrameKind, HEADER_LEN, Hello, decode_response,
};
use skein_proto::{PROTO_VERSION, Request, Response};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinHandle;

use crate::dispatch::ClientStream;
use crate::event_seq::SeqEventSink;
use crate::event_sink::EventSink;
use crate::transport::connection::Shared;
use crate::transport::{DaemonLink, HelloInfo, SocketServer};

/// Long enough for a loaded CI machine, short enough that a hang fails.
pub const LIMIT: Duration = Duration::from_secs(20);

pub async fn within<F: Future>(what: &str, f: F) -> F::Output {
    tokio::time::timeout(LIMIT, f)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// A unique endpoint of this OS's kind, and what keeps it alive.
pub struct TestEndpoint {
    pub endpoint: Endpoint,
    /// The directory the socket lives in (Unix); removed on drop.
    #[cfg(unix)]
    #[allow(dead_code)] // held only so the directory outlives the test
    pub dir: tempfile::TempDir,
}

pub fn test_endpoint() -> TestEndpoint {
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        TestEndpoint {
            endpoint: Endpoint::Pipe(format!(
                r"\\.\pipe\skein-transport-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            )),
        }
    }
    #[cfg(unix)]
    {
        // Short: a socket path is limited to about 100 bytes.
        let dir = tempfile::Builder::new().prefix("sk").tempdir().unwrap();
        let endpoint = Endpoint::Socket(dir.path().join("run").join("s.sock"));
        TestEndpoint { endpoint, dir }
    }
}

pub fn info() -> HelloInfo {
    HelloInfo {
        build: "build-under-test".to_owned(),
        daemon_id: "daemon-under-test".to_owned(),
        host_name: "host-under-test".to_owned(),
    }
}

/// An event sink that keeps nothing.
struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

/// A fresh sequencing sink over a no-op sink.
pub fn events() -> Arc<SeqEventSink> {
    SeqEventSink::new(Arc::new(NoEvents))
}

/// What one connection shares, for tests that serve a bare stream.
pub fn shared(handler: Arc<dyn DaemonLink>) -> Arc<Shared> {
    Arc::new(Shared::new(handler, events(), info()))
}

pub fn app_hello() -> Hello {
    Hello::new(ClientKind::App, vec![])
}

type Responder = dyn Fn(&Request) -> (Duration, Response) + Send + Sync;

/// A [`DaemonLink`] that records what it was asked and answers from a
/// closure, after the delay the closure names.
pub struct FakeLink {
    pub seen: parking_lot::Mutex<Vec<Request>>,
    responder: Box<Responder>,
}

impl FakeLink {
    pub fn new(
        responder: impl Fn(&Request) -> (Duration, Response) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            seen: parking_lot::Mutex::new(Vec::new()),
            responder: Box::new(responder),
        })
    }

    /// Answers every request at once with `response`.
    pub fn answering(response: Response) -> Arc<Self> {
        Self::new(move |_| (Duration::ZERO, response.clone()))
    }
}

impl DaemonLink for FakeLink {
    fn request(
        &self,
        request: Request,
        _stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let (delay, response) = (self.responder)(&request);
        self.seen.lock().push(request);
        async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            response
        }
        .boxed()
    }

    fn request_now(&self, request: Request, _stream: Option<ClientStream>) -> Response {
        let (_, response) = (self.responder)(&request);
        self.seen.lock().push(request);
        response
    }
}

/// A server bound on its own endpoint and serving on a task.
pub struct Served {
    pub ep: TestEndpoint,
    pub task: JoinHandle<()>,
    /// The sink the server stamps and subscribes from.
    pub events: Arc<SeqEventSink>,
}

impl Served {
    pub fn endpoint(&self) -> &Endpoint {
        &self.ep.endpoint
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn serve(handler: Arc<dyn DaemonLink>) -> Served {
    serve_on(test_endpoint(), handler)
}

pub fn serve_on(ep: TestEndpoint, handler: Arc<dyn DaemonLink>) -> Served {
    serve_with(ep, handler, events(), None)
}

/// A sequencing sink whose replay log keeps at most `max_events`.
pub fn events_with_caps(max_events: usize) -> Arc<SeqEventSink> {
    SeqEventSink::with_caps(Arc::new(NoEvents), max_events, usize::MAX)
}

/// [`serve_on`] with its own event sink and, optionally, a stream backlog cap.
pub fn serve_with(
    ep: TestEndpoint,
    handler: Arc<dyn DaemonLink>,
    events: Arc<SeqEventSink>,
    backlog_cap: Option<usize>,
) -> Served {
    let mut server =
        SocketServer::bind(&ep.endpoint, handler, info(), Arc::clone(&events)).unwrap();
    if let Some(cap) = backlog_cap {
        server = server.with_backlog_cap(cap);
    }
    let task = tokio::spawn(server.serve());
    Served { ep, task, events }
}

/// [`serve_on`] with a client router connected clients are registered in.
pub fn serve_with_clients(
    ep: TestEndpoint,
    handler: Arc<dyn DaemonLink>,
    clients: Arc<crate::client_router::ClientRouter>,
) -> Served {
    let events = events();
    let server = SocketServer::bind(&ep.endpoint, handler, info(), Arc::clone(&events))
        .unwrap()
        .with_clients(clients);
    let task = tokio::spawn(server.serve());
    Served { ep, task, events }
}

pub async fn connect(endpoint: &Endpoint) -> skein_client::Client {
    within(
        "connect",
        skein_client::Client::connect(endpoint, app_hello()),
    )
    .await
    .unwrap()
}

/// What a raw test client reads and writes.
pub trait RawStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> RawStream for T {}
pub type Raw = Box<dyn RawStream>;

/// Serves one in-memory connection of the given `origin` on a task and
/// returns the client end (handshaken) and the task (#978).
pub async fn serve_duplex(
    handler: Arc<dyn DaemonLink>,
    origin: crate::dispatch::ConnectionOrigin,
) -> (Raw, JoinHandle<()>) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let task = tokio::spawn(crate::transport::connection::serve_connection(
        server,
        shared(handler),
        origin,
    ));
    let mut raw: Raw = Box::new(client);
    raw_handshake(&mut raw).await;
    (raw, task)
}

/// Opens the OS stream with no hello and no checks of its own.
pub async fn raw_connect(endpoint: &Endpoint) -> Raw {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        const ERROR_PIPE_BUSY: i32 = 231;
        let Endpoint::Pipe(name) = endpoint else {
            panic!("not a pipe")
        };
        for _ in 0..200 {
            match ClientOptions::new().open(name) {
                Ok(c) => return Box::new(c),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(e) => panic!("open {name}: {e}"),
            }
        }
        panic!("pipe stayed busy")
    }
    #[cfg(unix)]
    {
        let Endpoint::Socket(path) = endpoint else {
            panic!("not a socket")
        };
        Box::new(tokio::net::UnixStream::connect(path).await.unwrap())
    }
}

/// One frame written the way a hand-rolled client would.
pub async fn write_raw_frame(s: &mut Raw, kind: u8, channel: u32, len: u32, payload: &[u8]) {
    let mut buf = vec![kind];
    buf.extend_from_slice(&channel.to_be_bytes());
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(payload);
    s.write_all(&buf).await.unwrap();
    s.flush().await.unwrap();
}

pub async fn write_frame(s: &mut Raw, kind: FrameKind, channel: u32, payload: &[u8]) {
    let len = u32::try_from(payload.len()).unwrap();
    write_raw_frame(s, kind as u8, channel, len, payload).await;
}

/// Reads one whole frame, or `None` at EOF (a reset counts as EOF).
pub async fn read_frame(s: &mut Raw) -> Option<(FrameHeader, Vec<u8>)> {
    let mut head = [0u8; HEADER_LEN];
    s.read_exact(&mut head).await.ok()?;
    let header = FrameHeader::decode(&head).unwrap();
    let mut payload = vec![0u8; header.len as usize];
    s.read_exact(&mut payload).await.ok()?;
    Some((header, payload))
}

/// A hello frame of this build, and the reply read back.
pub async fn raw_handshake(s: &mut Raw) {
    let hello = serde_json::to_vec(&app_hello()).unwrap();
    write_frame(s, FrameKind::Hello, 0, &hello).await;
    let (h, payload) = within("hello reply", read_frame(s)).await.unwrap();
    assert_eq!(h.kind, FrameKind::HelloReply);
    let reply: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(reply["status"], "ok");
    assert_eq!(reply["protoVersion"], PROTO_VERSION);
}

/// Sends a request frame with the typed body on `channel`.
pub async fn write_request(s: &mut Raw, channel: u32, request: &Request) {
    let body = serde_json::to_vec(request).unwrap();
    write_frame(s, FrameKind::Request, channel, &body).await;
}

/// Reads one response frame and decodes it.
pub async fn read_response(s: &mut Raw) -> (u32, Response) {
    let (h, payload) = within("response", read_frame(s))
        .await
        .expect("a response frame");
    (h.channel, decode_response(h.kind, &payload).unwrap())
}

/// The peer closes: EOF or a reset, nothing else arrives first.
pub async fn expect_closed(s: &mut Raw) {
    let mut rest = Vec::new();
    let r: io::Result<usize> = within("close", s.read_to_end(&mut rest)).await;
    assert!(
        rest.is_empty(),
        "unexpected bytes before close: {rest:?} ({r:?})"
    );
}
