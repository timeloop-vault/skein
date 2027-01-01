use std::future::Future;
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use skein_proto::wire::{Endpoint, FrameKind, Hello, HostOs, MAX_FRAME_LEN};
use skein_proto::{Request, Response};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::connect::{self, DaemonInfo};
use crate::error::ConnectError;
use crate::frame_io::{encode_frame, write_raw};
use crate::reader::read_loop;
use crate::state::{CONNECTION_CLOSED, Completion, Shared, Sink};
use crate::ws_stream::CloseReason;

pub(crate) struct Inner {
    pub(crate) shared: Arc<Shared>,
    /// Encoded frames for the writer task. Dropping it ends the writer.
    tx: mpsc::UnboundedSender<Vec<u8>>,
    /// Tells the reader task to stop when the last handle is dropped.
    stop: Arc<Notify>,
    info: DaemonInfo,
    /// Set by the WebSocket pump, before the connection reads as closed.
    close_reason: Arc<OnceLock<CloseReason>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop.notify_one();
        self.shared.fail();
    }
}

impl Inner {
    /// Registers a request (and its stream slot, if any) and queues its
    /// frame. Registration comes first, so nothing the daemon answers can
    /// beat it.
    pub(crate) fn open(
        &self,
        kind: FrameKind,
        payload: &[u8],
        completion: Completion,
        sink: Option<Sink>,
    ) -> Result<(u32, u64), String> {
        if u32::try_from(payload.len()).is_ok_and(|n| n <= MAX_FRAME_LEN) {
            // fits
        } else {
            return Err(format!(
                "request of {} bytes exceeds the frame limit of {MAX_FRAME_LEN}",
                payload.len()
            ));
        }
        let (id, token) = self.shared.register(completion, sink)?;
        if self.tx.send(encode_frame(kind, id, payload)).is_err() {
            self.shared.unregister(id);
            return Err(CONNECTION_CLOSED.to_string());
        }
        Ok((id, token))
    }

    /// Queues a payload-less frame; a dead writer is ignored, the reader
    /// ends everything on its own.
    pub(crate) fn send_empty(&self, kind: FrameKind, channel: u32) {
        let _ = self.tx.send(encode_frame(kind, channel, &[]));
    }
}

/// A connection to skeind. Cheap to clone and share; usable from many tasks
/// at once. Dropping the last handle closes the connection.
#[derive(Clone)]
pub struct Client {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) fn encode_request(request: &Request) -> Result<Vec<u8>, String> {
    serde_json::to_vec(request).map_err(|e| format!("cannot encode request: {e}"))
}

impl Client {
    /// Opens `endpoint`, sends `hello` and waits for the daemon's reply.
    ///
    /// # Errors
    /// See [`ConnectError`]; `VersionMismatch` names both versions.
    pub async fn connect(endpoint: &Endpoint, hello: Hello) -> Result<Self, ConnectError> {
        if let Endpoint::Remote(remote) = endpoint {
            let r = crate::remote::open(remote, &hello).await?;
            return Ok(Self::from_stream_with(r.stream, r.info, r.reason));
        }
        let (stream, info) = connect::open(endpoint, &hello).await?;
        Ok(Self::from_stream(stream, info))
    }

    /// Why the server ended the connection on purpose, if it did: `Some`
    /// only for a close with code 1008 and the reason text `revoked`,
    /// `expired` or `replaced`. `None` for local connections, network drops and any other
    /// close. Already set when [`closed`](Self::closed) resolves.
    #[must_use]
    pub fn close_reason(&self) -> Option<CloseReason> {
        self.inner.close_reason.get().copied()
    }

    /// Starts the reader and writer tasks over a handshaken stream. Must be
    /// called inside a tokio runtime.
    pub(crate) fn from_stream<S>(stream: S, info: DaemonInfo) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_stream_with(stream, info, Arc::new(OnceLock::new()))
    }

    /// [`from_stream`](Self::from_stream) with the slot a WebSocket pump
    /// records the server's close reason in.
    pub(crate) fn from_stream_with<S>(
        stream: S,
        info: DaemonInfo,
        close_reason: Arc<OnceLock<CloseReason>>,
    ) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (read_half, mut write_half) = tokio::io::split(stream);
        let shared = Arc::new(Shared::new());
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let stop = Arc::new(Notify::new());

        // The one writer: frames are written whole, one at a time.
        let writer_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            while let Some(bytes) = rx.recv().await {
                if let Err(e) = write_raw(&mut write_half, &bytes).await {
                    tracing::debug!("skeind write failed: {e}");
                    writer_shared.fail();
                    return;
                }
            }
            // Every handle is gone: close our side.
            let _ = write_half.shutdown().await;
        });

        // The one reader: routes frames by channel.
        let reader_shared = Arc::clone(&shared);
        let reader_stop = Arc::clone(&stop);
        let reader_tx = tx.clone();
        tokio::spawn(async move {
            let mut read_half = read_half;
            tokio::select! {
                () = read_loop(&mut read_half, &reader_shared, &reader_tx) => {}
                () = reader_stop.notified() => {}
            }
            reader_shared.fail();
        });

        Self {
            inner: Arc::new(Inner {
                shared,
                tx,
                stop,
                info,
                close_reason,
            }),
        }
    }

    /// The daemon's build (version string), from the hello reply.
    #[must_use]
    pub fn build(&self) -> &str {
        &self.inner.info.build
    }

    /// The daemon's instance id: new on every daemon start.
    #[must_use]
    pub fn instance_id(&self) -> &str {
        &self.inner.info.instance_id
    }

    /// The daemon's persistent id: the same across daemon restarts.
    #[must_use]
    pub fn daemon_id(&self) -> &str {
        &self.inner.info.daemon_id
    }

    /// The daemon's host name, for display only.
    #[must_use]
    pub fn host_name(&self) -> &str {
        &self.inner.info.host_name
    }

    /// The system the daemon runs on; `None` when it did not say.
    #[must_use]
    pub fn os(&self) -> Option<HostOs> {
        self.inner.info.os
    }

    pub(crate) fn downgrade(&self) -> Weak<Inner> {
        Arc::downgrade(&self.inner)
    }

    /// Sends a request. The request is queued when this is called; the
    /// returned future only waits for the answer and does not borrow `self`.
    /// A dropped connection resolves it to `Err("daemon connection closed")`.
    ///
    /// # Errors
    /// The future yields `Err` for a closed connection, an oversize request
    /// (never sent) or an undecodable response.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request(&self, request: Request) -> impl Future<Output = Response> + Send + 'static {
        answer(self.call(FrameKind::Request, &request))
    }

    /// Like [`request`](Self::request), as a `RequestNow` frame: the daemon
    /// runs it synchronously, in arrival order.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request_ordered(
        &self,
        request: Request,
    ) -> impl Future<Output = Response> + Send + 'static {
        answer(self.call(FrameKind::RequestNow, &request))
    }

    /// Sends a `RequestNow` request and blocks the calling thread until the
    /// answer arrives or `timeout` passes (then
    /// `Err("daemon did not answer in time")`). Must not be called from an
    /// async context: it parks the thread on a std channel.
    ///
    /// # Errors
    /// As [`request`](Self::request), plus the timeout above.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request_now_blocking(&self, request: Request, timeout: Duration) -> Response {
        let (tx, rx) = std_mpsc::channel();
        let done: Completion = Box::new(move |r| {
            let _ = tx.send(r);
        });
        self.send_request(FrameKind::RequestNow, &request, done, None)?;
        wait_blocking(&rx, timeout).unwrap_or_else(|t| Err(t.into()))
    }

    /// Resolves once the connection has ended (dropped, or a protocol
    /// error). A reconnecting layer waits on this.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut rx = self.inner.shared.subscribe_closed();
        async move {
            let _ = rx.wait_for(|closed| *closed).await;
        }
    }

    /// Queues `request` with an async completion.
    fn call(
        &self,
        kind: FrameKind,
        request: &Request,
    ) -> Result<oneshot::Receiver<Response>, String> {
        let (otx, orx) = oneshot::channel();
        let done: Completion = Box::new(move |r| {
            let _ = otx.send(r);
        });
        self.send_request(kind, request, done, None)?;
        Ok(orx)
    }

    /// Encodes and queues a request frame; the stream slot, if any, is
    /// registered with it.
    pub(crate) fn send_request(
        &self,
        kind: FrameKind,
        request: &Request,
        done: Completion,
        sink: Option<Sink>,
    ) -> Result<(u32, u64), String> {
        let payload = encode_request(request)?;
        self.inner.open(kind, &payload, done, sink)
    }
}

/// Waits for a queued request's answer.
pub(crate) async fn answer(rx: Result<oneshot::Receiver<Response>, String>) -> Response {
    match rx {
        Ok(rx) => rx
            .await
            .unwrap_or_else(|_| Err(CONNECTION_CLOSED.to_string())),
        Err(e) => Err(e),
    }
}

/// The daemon did not answer within the blocking call's timeout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TimedOut;

/// The text a timed-out blocking call returns.
const TIMED_OUT: &str = "daemon did not answer in time";

impl From<TimedOut> for String {
    fn from(_: TimedOut) -> Self {
        TIMED_OUT.to_string()
    }
}

/// The blocking wait behind the `*_blocking` calls.
///
/// On a timeout the pending entry is deliberately kept until the late
/// response or the disconnect: freeing the id early could deliver a late
/// response to a reused id.
pub(crate) fn wait_blocking(
    rx: &std_mpsc::Receiver<Response>,
    timeout: Duration,
) -> Result<Response, TimedOut> {
    match rx.recv_timeout(timeout) {
        Ok(r) => Ok(r),
        Err(std_mpsc::RecvTimeoutError::Timeout) => Err(TimedOut),
        Err(std_mpsc::RecvTimeoutError::Disconnected) => Ok(Err(CONNECTION_CLOSED.to_string())),
    }
}
