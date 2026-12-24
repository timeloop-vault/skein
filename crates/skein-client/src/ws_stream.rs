//! A client WebSocket as a byte stream (#980), the mirror of the daemon's
//! `transport/net/ws_stream.rs`. `pump` moves bytes between the WebSocket and
//! one end of an in-memory duplex pipe whose other end is what the handshake
//! and the `Client` read and write. Message boundaries mean nothing.
//!
//! The pump ends on any failure by dropping its pipe end, so the client's
//! reader sees EOF and fails the connection exactly as for a local socket.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

/// Why the server ended a live connection on purpose (WebSocket close code
/// 1008 with this exact reason text). Not a network fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// The device token was revoked: reconnecting with it cannot succeed.
    Revoked,
    /// The device token expired: reconnecting with it cannot succeed.
    Expired,
    /// A newer connection with the same credential took over.
    Replaced,
}

/// The slot the pump fills before it drops its pipe end.
pub(crate) type ReasonSlot = Arc<OnceLock<CloseReason>>;

/// Capacity of the in-memory pipe between the client and the pump.
pub(crate) const PIPE_CAPACITY: usize = 64 * 1024;

/// The pump's clock and sizes; tests shorten them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timings {
    /// A Ping goes out this often.
    pub ping_interval: Duration,
    /// Nothing at all arriving for this long ends the pump.
    pub silence_timeout: Duration,
    /// The longest one send to the WebSocket may take.
    pub write_timeout: Duration,
    /// The largest Binary message the pump sends. The server refuses messages
    /// over 4 MiB and restarts its silence clock per whole message.
    pub write_chunk: usize,
    /// How long the closing handshake may take.
    pub close_grace: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            ping_interval: Duration::from_secs(20),
            silence_timeout: Duration::from_secs(60),
            write_timeout: Duration::from_secs(60),
            write_chunk: 64 * 1024,
            close_grace: Duration::from_secs(2),
        }
    }
}

enum Ended {
    /// The client dropped its pipe end.
    AppGone,
    /// The server closed, or the stream ended.
    PeerClosed,
    /// Nothing arrived for the silence timeout, or a send did not complete,
    /// or the WebSocket failed.
    Dead,
    /// A Text message: not part of the protocol.
    Text,
}

/// Runs until either side ends, then closes the WebSocket and returns.
pub(crate) async fn pump<S>(
    ws: WebSocketStream<S>,
    pipe: DuplexStream,
    timings: Timings,
    reason: ReasonSlot,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut stream) = ws.split();
    let (mut from_app, mut to_app) = tokio::io::split(pipe);
    let mut buf = vec![0u8; timings.write_chunk.max(1)];
    let mut ping = tokio::time::interval_at(
        Instant::now() + timings.ping_interval,
        timings.ping_interval,
    );
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let silence = tokio::time::sleep(timings.silence_timeout);
    tokio::pin!(silence);

    let ended = loop {
        tokio::select! {
            read = from_app.read(&mut buf) => match read {
                Ok(0) | Err(_) => break Ended::AppGone,
                Ok(n) => {
                    let message = Message::Binary(buf[..n].to_vec().into());
                    if bounded(timings.write_timeout, sink.send(message)).await.is_err() {
                        break Ended::Dead;
                    }
                }
            },
            _ = ping.tick() => {
                let message = Message::Ping(Vec::new().into());
                if bounded(timings.write_timeout, sink.send(message)).await.is_err() {
                    break Ended::Dead;
                }
            }
            () = &mut silence => break Ended::Dead,
            message = stream.next() => {
                silence.as_mut().reset(Instant::now() + timings.silence_timeout);
                match message {
                    None => break Ended::PeerClosed,
                    Some(Err(e)) => {
                        tracing::debug!("websocket read failed: {e}");
                        break Ended::Dead;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        if let Some(r) = close_reason(frame.as_ref()) {
                            let _ = reason.set(r);
                        }
                        break Ended::PeerClosed;
                    }
                    Some(Ok(Message::Text(_))) => break Ended::Text,
                    Some(Ok(Message::Binary(bytes))) => {
                        if to_app.write_all(&bytes).await.is_err() {
                            break Ended::AppGone;
                        }
                    }
                    // tungstenite queued the Pong when it read the Ping; it
                    // goes out on the next write or flush, so flush now.
                    Some(Ok(Message::Ping(_))) => {
                        if bounded(timings.write_timeout, sink.flush()).await.is_err() {
                            break Ended::Dead;
                        }
                    }
                    Some(Ok(Message::Pong(_) | Message::Frame(_))) => {}
                }
            }
        }
    };

    // The reason is readable before the client can see EOF.
    drop(from_app);
    drop(to_app);

    let close = match ended {
        Ended::Text => Some(Some(CloseFrame {
            code: CloseCode::Unsupported,
            reason: "binary only".into(),
        })),
        // A peer's Close is answered by tungstenite; flushing sends it.
        Ended::AppGone | Ended::PeerClosed => Some(None),
        Ended::Dead => None,
    };
    if let Some(frame) = close {
        let _ = tokio::time::timeout(timings.close_grace, async {
            let _ = sink.send(Message::Close(frame)).await;
            let _ = sink.close().await;
        })
        .await;
    }
}

/// `Some` only for code 1008 with exactly `revoked`, `expired` or `replaced`.
fn close_reason(frame: Option<&CloseFrame>) -> Option<CloseReason> {
    let frame = frame?;
    if frame.code != CloseCode::Policy {
        return None;
    }
    match frame.reason.as_str() {
        "revoked" => Some(CloseReason::Revoked),
        "expired" => Some(CloseReason::Expired),
        "replaced" => Some(CloseReason::Replaced),
        _ => None,
    }
}

/// One send (or flush), failed when it errors or takes longer than `limit`.
async fn bounded<F, T, E>(limit: Duration, op: F) -> Result<T, ()>
where
    F: Future<Output = Result<T, E>>,
{
    match tokio::time::timeout(limit, op).await {
        Ok(Ok(v)) => Ok(v),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests;
