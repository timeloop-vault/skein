//! A WebSocket as a byte stream (#978, D9). `pump` moves bytes between the
//! WebSocket and one end of an in-memory duplex pipe whose other end is what
//! `serve_connection` reads and writes. Message boundaries mean nothing: a
//! frame may span many messages and a message may hold several frames.
//!
//! Backpressure holds both ways because the pipe is bounded: a peer that does
//! not read stalls the pump's write, then the connection's outbox, whose own
//! backlog cap closes the connection; a connection that does not read stalls
//! the pump's write into the pipe, then the WebSocket read, then TCP.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
use tokio::time::MissedTickBehavior;

use super::NetLimits;

/// How long the closing handshake may take; also how long the pump gets to
/// finish once `serve_connection` has ended.
pub(super) const CLOSE_GRACE: Duration = Duration::from_secs(2);

/// WebSocket close code: a data type the endpoint cannot accept.
const CLOSE_UNSUPPORTED_DATA: u16 = 1003;

/// WebSocket close code: policy violation (revoked, expired, or a peer
/// connection `replaced` by a newer one).
const CLOSE_POLICY: u16 = 1008;

/// Why the receiving side stopped.
enum Ended {
    /// A Close message or the stream's end.
    PeerClosed,
    /// Nothing arrived for `silence_timeout`.
    Silent,
    /// A Text message: not part of the protocol.
    Text,
    /// A WebSocket error (also a message over the size limit).
    Error,
    /// `serve_connection` dropped its end.
    AppGone,
    /// The connection was revoked, expired or `replaced`; the text is the
    /// close reason.
    Policy(&'static str),
}

/// Runs until either side ends or `stop` resolves, then sends a Close and
/// returns, dropping the pipe end so `serve_connection` sees EOF and runs its
/// own cleanup. `stop` yields the reason text of a policy close (1008).
pub(super) async fn pump(
    ws: WebSocket,
    pipe: DuplexStream,
    limits: &NetLimits,
    stop: impl Future<Output = &'static str>,
) {
    let (mut sink, mut stream) = ws.split();
    let (from_app, to_app) = tokio::io::split(pipe);
    let chunk = limits.chunk();
    let ended = tokio::select! {
        ended = receive(&mut stream, to_app, limits.silence_timeout) => Some(ended),
        r = send(&mut sink, from_app, chunk, limits.ping_interval, limits.silence_timeout) => {
            if let Err(e) = r {
                tracing::debug!(error = %e, "websocket write failed");
            }
            None
        }
        reason = stop => Some(Ended::Policy(reason)),
    };
    let close = match ended {
        Some(Ended::Policy(reason)) => Some(CloseFrame {
            code: CLOSE_POLICY,
            reason: reason.into(),
        }),
        Some(Ended::Text) => Some(CloseFrame {
            code: CLOSE_UNSUPPORTED_DATA,
            reason: "binary only".into(),
        }),
        Some(Ended::Silent) => {
            tracing::debug!("websocket peer silent, dropped");
            None
        }
        Some(Ended::Error) => {
            tracing::debug!("websocket error");
            None
        }
        _ => None,
    };
    let _ = tokio::time::timeout(CLOSE_GRACE, async {
        let _ = sink.send(Message::Close(close)).await;
        let _ = sink.close().await;
    })
    .await;
}

/// Pipe to WebSocket: binary messages of at most `chunk` bytes, a ping every
/// `ping_interval`. Ends with `Ok` when the pipe reaches EOF. Every send is
/// bounded by `write_timeout`: a peer that takes no bytes for that long is as
/// dead as a silent one, however often it pings.
async fn send(
    sink: &mut SplitSink<WebSocket, Message>,
    mut from_app: ReadHalf<DuplexStream>,
    chunk: usize,
    ping_interval: Duration,
    write_timeout: Duration,
) -> Result<(), axum::Error> {
    let mut buf = vec![0u8; chunk];
    let mut ping =
        tokio::time::interval_at(tokio::time::Instant::now() + ping_interval, ping_interval);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            read = from_app.read(&mut buf) => match read {
                Ok(0) | Err(_) => return Ok(()),
                Ok(n) => bounded(sink, Message::Binary(Bytes::copy_from_slice(&buf[..n])), write_timeout).await?,
            },
            _ = ping.tick() => bounded(sink, Message::Ping(Bytes::new()), write_timeout).await?,
        }
    }
}

/// One send, ended with an error when it takes longer than `limit`.
async fn bounded(
    sink: &mut SplitSink<WebSocket, Message>,
    message: Message,
    limit: Duration,
) -> Result<(), axum::Error> {
    match tokio::time::timeout(limit, sink.send(message)).await {
        Ok(result) => result,
        Err(_) => Err(axum::Error::new(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "websocket write timed out",
        ))),
    }
}

/// WebSocket to pipe. Any message, ping and pong included, restarts the
/// silence clock.
async fn receive(
    stream: &mut SplitStream<WebSocket>,
    mut to_app: WriteHalf<DuplexStream>,
    silence: Duration,
) -> Ended {
    loop {
        match tokio::time::timeout(silence, stream.next()).await {
            Err(_) => return Ended::Silent,
            Ok(None | Some(Ok(Message::Close(_)))) => return Ended::PeerClosed,
            Ok(Some(Err(_))) => return Ended::Error,
            Ok(Some(Ok(Message::Text(_)))) => return Ended::Text,
            Ok(Some(Ok(Message::Binary(bytes)))) => {
                if to_app.write_all(&bytes).await.is_err() {
                    return Ended::AppGone;
                }
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
        }
    }
}
