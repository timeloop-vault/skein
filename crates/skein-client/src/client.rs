use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use skein_proto::wire::{Endpoint, FrameKind, Hello, MAX_FRAME_LEN, decode_response};
use skein_proto::{Request, Response};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, mpsc, oneshot, watch};

use crate::connect::{self, DaemonInfo};
use crate::error::ConnectError;
use crate::frame_io::{FrameError, encode_frame, read_frame, write_raw};

const CLOSED: &str = "daemon connection closed";

struct State {
    pending: HashMap<u32, oneshot::Sender<Response>>,
    next_id: u32,
    closed: bool,
}

/// State shared by the client handles and the reader and writer tasks.
struct Shared {
    state: Mutex<State>,
    closed_tx: watch::Sender<bool>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Marks the connection ended and fails everything in flight.
    fn fail(&self) {
        let drained: Vec<_> = {
            let mut st = self.lock();
            st.closed = true;
            st.pending.drain().collect()
        };
        for (_, tx) in drained {
            let _ = tx.send(Err(CLOSED.to_string()));
        }
        self.closed_tx.send_replace(true);
    }
}

struct Inner {
    shared: Arc<Shared>,
    /// Encoded frames for the writer task. Dropping it ends the writer.
    tx: mpsc::UnboundedSender<Vec<u8>>,
    /// Tells the reader task to stop when the last handle is dropped.
    stop: Arc<Notify>,
    info: DaemonInfo,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop.notify_one();
        self.shared.fail();
    }
}

/// A connection to skeind. Cheap to clone and share; usable from many tasks
/// at once. Dropping the last handle closes the connection.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    /// Opens `endpoint`, sends `hello` and waits for the daemon's reply.
    ///
    /// # Errors
    /// See [`ConnectError`]; `VersionMismatch` names both versions.
    pub async fn connect(endpoint: &Endpoint, hello: Hello) -> Result<Self, ConnectError> {
        let (stream, info) = connect::open(endpoint, &hello).await?;
        Ok(Self::from_stream(stream, info))
    }

    /// Starts the reader and writer tasks over a handshaken stream. Must be
    /// called inside a tokio runtime.
    fn from_stream<S>(stream: S, info: DaemonInfo) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (read_half, mut write_half) = tokio::io::split(stream);
        let (closed_tx, _) = watch::channel(false);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                pending: HashMap::new(),
                next_id: 0,
                closed: false,
            }),
            closed_tx,
        });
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

        // The one reader: routes response frames by channel.
        let reader_shared = Arc::clone(&shared);
        let reader_stop = Arc::clone(&stop);
        tokio::spawn(async move {
            let mut read_half = read_half;
            tokio::select! {
                () = read_loop(&mut read_half, &reader_shared) => {}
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

    /// Sends a request. The request is queued when this is called; the
    /// returned future only waits for the answer and does not borrow `self`.
    /// A dropped connection resolves it to `Err("daemon connection closed")`.
    ///
    /// # Errors
    /// The future yields `Err` for a closed connection, an oversize request
    /// (never sent) or an undecodable response.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request(&self, request: Request) -> impl Future<Output = Response> + Send + 'static {
        let rx = self.start(&request);
        async move {
            match rx {
                Ok(rx) => rx.await.unwrap_or_else(|_| Err(CLOSED.to_string())),
                Err(e) => Err(e),
            }
        }
    }

    /// Resolves once the connection has ended (dropped, or a protocol
    /// error). A reconnecting layer waits on this.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut rx = self.inner.shared.closed_tx.subscribe();
        async move {
            let _ = rx.wait_for(|closed| *closed).await;
        }
    }

    fn start(&self, request: &Request) -> Result<oneshot::Receiver<Response>, String> {
        let payload =
            serde_json::to_vec(request).map_err(|e| format!("cannot encode request: {e}"))?;
        if u32::try_from(payload.len()).is_ok_and(|n| n <= MAX_FRAME_LEN) {
            // fits
        } else {
            return Err(format!(
                "request of {} bytes exceeds the frame limit of {MAX_FRAME_LEN}",
                payload.len()
            ));
        }
        let (otx, orx) = oneshot::channel();
        let id = {
            let mut st = self.inner.shared.lock();
            if st.closed {
                return Err(CLOSED.to_string());
            }
            // Non-zero, and not one still in flight; wraps safely.
            let mut id = st.next_id;
            loop {
                id = id.wrapping_add(1);
                if id != 0 && !st.pending.contains_key(&id) {
                    break;
                }
            }
            st.next_id = id;
            st.pending.insert(id, otx);
            id
        };
        let frame = encode_frame(FrameKind::Request, id, &payload);
        if self.inner.tx.send(frame).is_err() {
            self.inner.shared.lock().pending.remove(&id);
            return Err(CLOSED.to_string());
        }
        Ok(orx)
    }
}

async fn read_loop<R: AsyncRead + Unpin>(r: &mut R, shared: &Shared) {
    loop {
        let frame = match read_frame(r).await {
            Ok(f) => f,
            Err(FrameError::Io(e)) => {
                tracing::debug!("skeind connection ended: {e}");
                return;
            }
            Err(FrameError::Wire(e)) => {
                tracing::warn!("skeind protocol error: {e}");
                return;
            }
        };
        let channel = frame.header.channel;
        match frame.header.kind {
            kind @ (FrameKind::ResponseJson | FrameKind::ResponseBytes) => {
                let response = decode_response(kind, &frame.payload)
                    .unwrap_or_else(|e| Err(format!("undecodable response: {e}")));
                let tx = shared.lock().pending.remove(&channel);
                if let Some(tx) = tx {
                    let _ = tx.send(response);
                } else {
                    tracing::warn!("response on unknown channel {channel}, ignored");
                }
            }
            // #796 adds the event and PTY frames (0x20 and up) here.
            other => {
                tracing::warn!("unexpected {other:?} frame from skeind, closing");
                return;
            }
        }
    }
}
