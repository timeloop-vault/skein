//! Per-connection ordering and bound (#795): requests reach the handler in
//! arrival order, and a client that does not read is not served without limit.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::json;
use skein_proto::request::FsRequest;
use skein_proto::wire::{FrameHeader, FrameKind, HEADER_LEN, decode_response};
use skein_proto::{Reply, Request, Response};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;

use super::support::{
    FakeLink, raw_connect, raw_handshake, read_response, serve, within, write_frame, write_request,
};
use super::support_streams::{ensure_running, eventually};
use crate::dispatch::ClientStream;
use crate::transport::DaemonLink;
use crate::transport::connection::MAX_IN_FLIGHT;
use skein_proto::streams::PtyEvent;

fn read_file(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

/// One request frame as bytes: kind, channel, length, body.
fn request_frame(channel: u32, request: &Request) -> Vec<u8> {
    let body = serde_json::to_vec(request).unwrap();
    let mut buf = vec![FrameKind::Request as u8];
    buf.extend_from_slice(&channel.to_be_bytes());
    buf.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
    buf.extend_from_slice(&body);
    buf
}

async fn read_response_from<R: AsyncRead + Unpin>(r: &mut R) -> (u32, Response) {
    let mut head = [0u8; HEADER_LEN];
    r.read_exact(&mut head).await.unwrap();
    let header = FrameHeader::decode(&head).unwrap();
    let mut payload = vec![0u8; header.len as usize];
    r.read_exact(&mut payload).await.unwrap();
    (
        header.channel,
        decode_response(header.kind, &payload).unwrap(),
    )
}

/// The order keys on the request's own `path`, which the fake link records
/// when `request` is CALLED (not when its future completes).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_reach_the_handler_in_the_order_they_were_sent() {
    const N: u32 = 300;
    let link = FakeLink::answering(Ok(Reply::Json(json!(null))));
    let s = serve(link.clone());
    let mut raw = raw_connect(s.endpoint()).await;
    raw_handshake(&mut raw).await;

    let (mut rd, mut wr) = tokio::io::split(raw);
    let mut all = Vec::new();
    for n in 0..N {
        all.extend(request_frame(n + 1, &read_file(&n.to_string())));
    }
    let writer = tokio::spawn(async move {
        wr.write_all(&all).await.unwrap();
        wr.flush().await.unwrap();
        wr
    });
    for _ in 0..N {
        let (_, response) = within("response", read_response_from(&mut rd)).await;
        assert!(response.is_ok());
    }
    let _wr = within("writer", writer).await.unwrap();

    let seen: Vec<String> = link
        .seen
        .lock()
        .iter()
        .map(|r| match r {
            Request::Fs(FsRequest::ReadFileText { path }) => path.clone(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    let sent: Vec<String> = (0..N).map(|n| n.to_string()).collect();
    assert_eq!(seen, sent);
}

/// Blocks every request until the test opens the gate, and counts how many
/// were handed over and not yet answered.
struct GatedLink {
    gate: Arc<Semaphore>,
    outstanding: Arc<AtomicUsize>,
    max: Arc<AtomicUsize>,
}

impl DaemonLink for GatedLink {
    fn request(
        &self,
        _request: Request,
        _stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let now = self.outstanding.fetch_add(1, Ordering::SeqCst) + 1;
        self.max.fetch_max(now, Ordering::SeqCst);
        let (gate, outstanding) = (Arc::clone(&self.gate), Arc::clone(&self.outstanding));
        async move {
            gate.acquire().await.unwrap().forget();
            outstanding.fetch_sub(1, Ordering::SeqCst);
            Ok(Reply::Json(json!("done")))
        }
        .boxed()
    }

    fn request_now(&self, _request: Request, _stream: Option<ClientStream>) -> Response {
        Err("not used".to_owned())
    }
}

/// Keeps the stream of a stream-opening request (answering it at once) and
/// holds every other request until the test opens the gate.
struct StreamKeepingLink {
    gate: Arc<Semaphore>,
    outstanding: Arc<AtomicUsize>,
    stream: parking_lot::Mutex<Option<ClientStream>>,
}

impl DaemonLink for StreamKeepingLink {
    fn request(
        &self,
        _request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        if stream.is_some() {
            *self.stream.lock() = stream;
            return async { Ok(Reply::Json(json!("opened"))) }.boxed();
        }
        self.outstanding.fetch_add(1, Ordering::SeqCst);
        let gate = Arc::clone(&self.gate);
        async move {
            gate.acquire().await.unwrap().forget();
            Ok(Reply::Json(json!("done")))
        }
        .boxed()
    }

    fn request_now(&self, _request: Request, _stream: Option<ClientStream>) -> Response {
        Err("not used".to_owned())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stream_close_is_processed_at_the_in_flight_cap() {
    let link = Arc::new(StreamKeepingLink {
        gate: Arc::new(Semaphore::new(0)),
        outstanding: Arc::new(AtomicUsize::new(0)),
        stream: parking_lot::Mutex::new(None),
    });
    let s = serve(link.clone());
    let mut raw = raw_connect(s.endpoint()).await;
    raw_handshake(&mut raw).await;

    write_request(&mut raw, 1, &ensure_running()).await;
    assert_eq!(read_response(&mut raw).await.0, 1);
    eventually("the stream reaches the handler", || {
        link.stream.lock().is_some()
    })
    .await;

    let mut all = Vec::new();
    for n in 0..MAX_IN_FLIGHT {
        all.extend(request_frame(
            u32::try_from(n).unwrap() + 2,
            &read_file("x"),
        ));
    }
    raw.write_all(&all).await.unwrap();
    raw.flush().await.unwrap();
    within("cap reached", async {
        while link.outstanding.load(Ordering::SeqCst) < MAX_IN_FLIGHT {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;

    write_frame(&mut raw, FrameKind::StreamClose, 1, &[]).await;
    let ClientStream::Pty(sink) = link.stream.lock().take().unwrap() else {
        panic!("not a pty stream")
    };
    // None of the held requests has been released.
    eventually("the close is processed", || {
        sink.send(PtyEvent::Data { chunk: "x".into() }).is_err()
    })
    .await;
    assert_eq!(link.outstanding.load(Ordering::SeqCst), MAX_IN_FLIGHT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_does_not_read_is_held_at_the_in_flight_cap() {
    let extra = 50usize;
    let total = MAX_IN_FLIGHT + extra;
    let link = Arc::new(GatedLink {
        gate: Arc::new(Semaphore::new(0)),
        outstanding: Arc::new(AtomicUsize::new(0)),
        max: Arc::new(AtomicUsize::new(0)),
    });
    let s = serve(link.clone());
    let mut raw = raw_connect(s.endpoint()).await;
    raw_handshake(&mut raw).await;

    let (mut rd, mut wr) = tokio::io::split(raw);
    let mut all = Vec::new();
    for n in 0..total {
        all.extend(request_frame(
            u32::try_from(n).unwrap() + 1,
            &read_file("x"),
        ));
    }
    // Written from a task: the server stops reading at the cap, so a write
    // larger than the pipe's buffer would otherwise block the test.
    let writer = tokio::spawn(async move {
        wr.write_all(&all).await.unwrap();
        wr.flush().await.unwrap();
        wr
    });

    within("cap reached", async {
        while link.outstanding.load(Ordering::SeqCst) < MAX_IN_FLIGHT {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    // Give an over-admitting server time to show itself.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(link.outstanding.load(Ordering::SeqCst), MAX_IN_FLIGHT);
    assert_eq!(link.max.load(Ordering::SeqCst), MAX_IN_FLIGHT);

    link.gate.add_permits(total + 1);
    let mut channels = Vec::new();
    for _ in 0..total {
        let (channel, response) = within("response", read_response_from(&mut rd)).await;
        assert_eq!(response, Ok(Reply::Json(json!("done"))));
        channels.push(channel);
    }
    channels.sort_unstable();
    let expected: Vec<u32> = (1..=u32::try_from(total).unwrap()).collect();
    assert_eq!(channels, expected);
    assert!(link.max.load(Ordering::SeqCst) <= MAX_IN_FLIGHT);

    // The connection still works.
    let wr = within("writer", writer).await.unwrap();
    let mut raw = rd.unsplit(wr);
    let more = request_frame(9999, &read_file("again"));
    raw.write_all(&more).await.unwrap();
    raw.flush().await.unwrap();
    let (channel, response) = read_response(&mut raw).await;
    assert_eq!(channel, 9999);
    assert_eq!(response, Ok(Reply::Json(json!("done"))));
}
