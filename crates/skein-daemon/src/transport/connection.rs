//! One client connection of the socket server (#795): the hello handshake,
//! then the request loop. Generic over the stream, so the named pipe and the
//! Unix socket share all of it.

use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use skein_proto::wire::{
    Capability, ClientKind, FrameKind, HelloReply, MAX_FRAME_LEN, encode_response, parse_hello,
    peek_proto_version, refused_reply,
};
use skein_proto::{PROTO_VERSION, Request, Response};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, WriteHalf};
use tokio::sync::{Semaphore, mpsc};

use super::DaemonLink;
use super::frame_io::{read_frame, write_frame};

/// How long a new connection has to send its hello.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

/// Requests one connection may have in flight (read, not yet answered into
/// the writer's queue); also the capacity of its outgoing queue.
pub(super) const MAX_IN_FLIGHT: usize = 256;

/// What the daemon says about itself in its hello reply.
#[derive(Debug, Clone)]
pub struct HelloInfo {
    /// The build version string.
    pub build: String,
    /// The daemon's instance id (`SeqEventSink::instance_id`).
    pub instance_id: String,
}

/// What a connection said about itself in its hello. #797 routes
/// daemon-to-client requests by it; nothing reads it yet.
#[derive(Debug)]
#[expect(dead_code, reason = "capabilities are read by #797's request routing")]
struct Peer {
    kind: ClientKind,
    capabilities: Vec<Capability>,
}

/// One encoded response on its way to the writer task.
type Outgoing = (FrameKind, u32, Vec<u8>);

/// Serves one connection until it ends. A protocol error closes this
/// connection only.
pub(super) async fn serve_connection<S>(
    stream: S,
    handler: Arc<dyn DaemonLink>,
    info: Arc<HelloInfo>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut reader, mut writer) = tokio::io::split(stream);

    let Some(peer) = handshake(&mut reader, &mut writer, &info).await else {
        return;
    };
    tracing::debug!(kind = ?peer.kind, "socket client connected");

    // Backpressure. At most MAX_IN_FLIGHT requests are between "read from the
    // client" and "response handed to the writer"; the permit is taken
    // BEFORE the next frame is read, so a client at the cap is simply not
    // read until one finishes. The outgoing queue has the same capacity, so
    // a response's send never waits on queue space (every queued response
    // still holds its permit); a stalled writer still blocks the tasks, which
    // stops the read loop through the permits. No deadlock: each permit
    // holder awaits only its handler and then `send`, and `send` fails at
    // once when the writer is gone (client disconnected), so the permit is
    // always released and the read loop, if it was waiting for one, goes on
    // to see the disconnect.
    let permits = Arc::new(Semaphore::new(MAX_IN_FLIGHT));
    let (tx, rx) = mpsc::channel::<Outgoing>(MAX_IN_FLIGHT);
    tokio::spawn(write_loop(writer, rx));

    loop {
        let Ok(permit) = Arc::clone(&permits).acquire_owned().await else {
            break;
        };
        let (header, payload) = match read_frame(&mut reader).await {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(error = %e, "socket client protocol error, closing");
                break;
            }
        };
        if header.kind != FrameKind::Request || header.channel == 0 {
            tracing::warn!(kind = ?header.kind, channel = header.channel, "unexpected frame after hello, closing");
            break;
        }
        // Ordering guarantee: requests are handed to the handler in arrival
        // order (the call happens here, in the read loop). Completion order
        // is not guaranteed; responses are matched by channel.
        let pending = start_request(handler.as_ref(), &payload);
        let tx = tx.clone();
        tokio::spawn(async move {
            let response = pending.await;
            let (kind, body) = fit(encode_response(&response));
            // The writer is gone when the client disconnected: drop quietly.
            let _ = tx.send((kind, header.channel, body)).await;
            drop(permit);
        });
    }
    tracing::debug!("socket client disconnected");
}

/// Reads the hello within [`HELLO_TIMEOUT`] and answers it; `None` closes.
async fn handshake<R, W>(reader: &mut R, writer: &mut W, info: &HelloInfo) -> Option<Peer>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let first = tokio::time::timeout(HELLO_TIMEOUT, read_frame(reader)).await;
    let (header, payload) = match first {
        Ok(Ok(Some(frame))) => frame,
        Ok(Ok(None)) => return None,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "socket hello failed");
            return None;
        }
        Err(_) => {
            tracing::warn!("socket client sent no hello in time, closing");
            return None;
        }
    };
    if header.kind != FrameKind::Hello {
        tracing::warn!(kind = ?header.kind, "first frame was not a hello, closing");
        return None;
    }
    let client_version = match peek_proto_version(&payload) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "unreadable hello, closing");
            return None;
        }
    };
    if client_version != PROTO_VERSION {
        tracing::info!(
            client_version,
            "refusing a client with another protocol version"
        );
        send_hello_reply(writer, &refused_reply(client_version)).await;
        return None;
    }
    let hello = match parse_hello(&payload) {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!(error = %e, "malformed hello, closing");
            return None;
        }
    };
    let reply = HelloReply::Ok {
        proto_version: PROTO_VERSION,
        build: info.build.clone(),
        instance_id: info.instance_id.clone(),
    };
    if !send_hello_reply(writer, &reply).await {
        return None;
    }
    Some(Peer {
        kind: hello.client_kind,
        capabilities: hello.capabilities,
    })
}

async fn send_hello_reply<W: AsyncWrite + Unpin>(writer: &mut W, reply: &HelloReply) -> bool {
    let Ok(body) = serde_json::to_vec(reply) else {
        return false;
    };
    write_frame(writer, FrameKind::HelloReply, 0, &body)
        .await
        .is_ok()
}

/// Decodes one request and hands it to the handler NOW, returning the
/// future of its response; bad JSON is a ready error response.
fn start_request(handler: &dyn DaemonLink, payload: &[u8]) -> BoxFuture<'static, Response> {
    let request: Request = match serde_json::from_slice(payload) {
        Ok(r) => r,
        Err(e) => {
            let response = Err(format!("malformed request: {e}"));
            return async move { response }.boxed();
        }
    };
    // No stream over the socket until #796; the dispatcher already answers
    // "<name> needs a stream" for those, which only needs the pointer.
    let fut = handler.request(request, None);
    async move {
        fut.await.map_err(|e| {
            if e.ends_with("needs a stream") {
                format!("{e}; streams are not available over the socket yet (#796)")
            } else {
                e
            }
        })
    }
    .boxed()
}

/// A response too long for one frame becomes an error response.
fn fit((kind, body): (FrameKind, Vec<u8>)) -> (FrameKind, Vec<u8>) {
    if u32::try_from(body.len()).is_ok_and(|n| n <= MAX_FRAME_LEN) {
        return (kind, body);
    }
    let too_long: Response = Err(format!(
        "response of {} bytes exceeds the {MAX_FRAME_LEN} byte frame limit",
        body.len()
    ));
    encode_response(&too_long)
}

/// The one writer of a connection, so frames never interleave. Ends when
/// every sender is gone or the stream fails.
async fn write_loop<S>(mut writer: WriteHalf<S>, mut rx: mpsc::Receiver<Outgoing>)
where
    S: AsyncWrite + Unpin,
{
    while let Some((kind, channel, body)) = rx.recv().await {
        if let Err(e) = write_frame(&mut writer, kind, channel, &body).await {
            tracing::debug!(error = %e, "socket write failed, dropping responses");
            return;
        }
    }
    let _ = writer.shutdown().await;
}
