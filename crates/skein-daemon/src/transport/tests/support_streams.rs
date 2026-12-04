//! Helpers of the stream, subscription and ordering tests (#796): a link that
//! keeps the streams it is given, request builders and wire readers.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use serde_json::json;
use skein_proto::request::{DesignRequest, FsRequest, HarnessEventsRequest};
use skein_proto::request::{RoomsRequest, RunnerRequest};
use skein_proto::streams::{ClaudeEvent, OpencodeEvent, PtyEvent};
use skein_proto::wire::FrameKind;
use skein_proto::{LoggedEvent, Reply, Request, Response};

use super::support::{LIMIT, Raw, raw_connect, raw_handshake, read_frame, within};
use crate::dispatch::ClientStream;
use crate::event_seq::SeqEventSink;
use crate::event_sink::EventSink;
use crate::stream_sink::StreamSink;
use crate::transport::DaemonLink;

/// What the handler was asked.
#[derive(Debug, Clone)]
pub struct Call {
    /// Came as `request_now` (a `RequestNow` frame).
    pub now: bool,
    pub had_stream: bool,
    pub request: Request,
}

/// A [`DaemonLink`] that keeps every stream it is given, so the test can send
/// through it, and answers stream-opening requests itself.
#[derive(Default)]
pub struct StreamLink {
    streams: Mutex<VecDeque<ClientStream>>,
    pub calls: Mutex<Vec<Call>>,
    refuse_streams: AtomicBool,
}

impl StreamLink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Stream-opening requests are answered with an error, and the stream is
    /// dropped at once.
    pub fn refusing() -> Arc<Self> {
        let link = Self::default();
        link.refuse_streams.store(true, Ordering::Release);
        Arc::new(link)
    }

    /// The next stream the handler was given.
    pub async fn stream(&self) -> ClientStream {
        let mut found = None;
        eventually("a stream reaches the handler", || {
            found = self.streams.lock().pop_front();
            found.is_some()
        })
        .await;
        found.unwrap()
    }

    pub async fn pty(&self) -> Box<dyn StreamSink<PtyEvent>> {
        match self.stream().await {
            ClientStream::Pty(s) => s,
            _ => panic!("not a pty stream"),
        }
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().len()
    }

    fn handle(&self, request: Request, stream: Option<ClientStream>, now: bool) -> Response {
        self.calls.lock().push(Call {
            now,
            had_stream: stream.is_some(),
            request: request.clone(),
        });
        if request.stream_kind().is_some() {
            if self.refuse_streams.load(Ordering::Acquire) {
                return Err("refused by the test".to_owned());
            }
            if let Some(s) = stream {
                self.streams.lock().push_back(s);
            }
            return Ok(Reply::Json(json!({"opened": true})));
        }
        match request {
            Request::Fs(FsRequest::ReadFileText { path }) => Ok(Reply::Json(json!(path))),
            _ => Ok(Reply::Json(json!(null))),
        }
    }
}

impl DaemonLink for StreamLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let response = self.handle(request, stream, false);
        async move { response }.boxed()
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.handle(request, stream, true)
    }
}

/// Polls `cond` until it holds; panics after [`LIMIT`].
pub async fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < LIMIT, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub fn ensure_running() -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".into(),
        harness_id: "h".into(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
        run_shell: None,
    })
}

pub fn claude_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::ClaudeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        session_id: "s".into(),
        cwd: "/w".into(),
        fresh_process: true,
    })
}

pub fn opencode_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::OpencodeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        cwd: "/w".into(),
        port: 4000,
        session_id: None,
        sidecar_generation: None,
    })
}

pub fn design_watch() -> Request {
    Request::Design(DesignRequest::WatchStart {
        room_id: "r".into(),
    })
}

pub fn fs_read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

pub fn plain() -> Request {
    Request::Rooms(RoomsRequest::Flush)
}

pub fn claude_event() -> ClaudeEvent {
    ClaudeEvent::ToolUseStart {
        name: "Edit".into(),
    }
}

pub fn opencode_event() -> OpencodeEvent {
    OpencodeEvent::Connected
}

/// A raw connection past its hello.
pub async fn raw_session(endpoint: &skein_proto::wire::Endpoint) -> Raw {
    let mut raw = raw_connect(endpoint).await;
    raw_handshake(&mut raw).await;
    raw
}

/// The next frame, whose presence the test requires.
pub async fn frame(raw: &mut Raw) -> (skein_proto::wire::FrameHeader, Vec<u8>) {
    within("frame", read_frame(raw)).await.expect("a frame")
}

/// Reads frames until the connection ends; the way a test waits for a close
/// that may come after already-queued frames.
pub async fn drain_until_closed(raw: &mut Raw) -> Vec<FrameKind> {
    let mut kinds = Vec::new();
    while let Some((h, _)) = within("drain", read_frame(raw)).await {
        kinds.push(h.kind);
    }
    kinds
}

pub fn logged(payload: &[u8]) -> LoggedEvent {
    serde_json::from_slice(payload).expect("an Event payload")
}

/// Emits one event `tick` with payload `{"n": n}` through the daemon's sink.
pub fn emit(events: &SeqEventSink, n: u64) {
    events.emit_json("tick", format!(r#"{{"n":{n}}}"#)).unwrap();
}

/// A response frame, decoded.
pub fn response(kind: FrameKind, payload: &[u8]) -> Response {
    skein_proto::wire::decode_response(kind, payload).expect("a decodable response")
}
