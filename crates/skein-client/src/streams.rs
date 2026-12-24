//! Per-call streams: the receiver a stream-opening request hands back, and
//! the guard both receiver kinds use to tell the daemon they are gone.

use std::future::Future;
use std::sync::Weak;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use skein_proto::wire::{FrameKind, StreamItem};
use skein_proto::{Request, Response};
use tokio::sync::{mpsc, oneshot};

use crate::client::{Client, Inner, answer, wait_blocking};
use crate::state::{CONNECTION_CLOSED, Completion, Sink};

/// Sends `StreamClose` for a stream when its receiver is dropped before the
/// daemon ended it. Ignores a stream that has ended, or whose id has been
/// reused since (the token tells).
pub(crate) struct CloseGuard {
    inner: Weak<Inner>,
    id: u32,
    token: u64,
    armed: bool,
}

impl CloseGuard {
    pub(crate) fn new(inner: Weak<Inner>, id: u32, token: u64) -> Self {
        Self {
            inner,
            id,
            token,
            armed: true,
        }
    }

    /// The stream needs no close from us (the daemon never opened it).
    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let send = {
            let mut st = inner.shared.lock();
            match st.streams.get_mut(&self.id) {
                Some(slot) if slot.token == self.token && !matches!(slot.sink, Sink::Closed) => {
                    // From here on items for it are dropped until StreamEnd.
                    slot.sink = Sink::Closed;
                    true
                }
                _ => false,
            }
        };
        if send {
            inner.send_empty(FrameKind::StreamClose, self.id);
        }
    }
}

/// The items of one stream. `recv` returns `None` once the daemon ends it
/// or the connection fails. Dropping it asks the daemon to stop the stream.
pub struct StreamReceiver {
    rx: mpsc::UnboundedReceiver<StreamItem>,
    _guard: CloseGuard,
}

impl StreamReceiver {
    /// The next item, or `None` after the stream ended.
    pub async fn recv(&mut self) -> Option<StreamItem> {
        self.rx.recv().await
    }

    /// Like [`recv`](Self::recv), parking the thread. Not for async code.
    pub fn blocking_recv(&mut self) -> Option<StreamItem> {
        self.rx.blocking_recv()
    }

    /// An item that is already queued, if any.
    pub fn try_recv(&mut self) -> Option<StreamItem> {
        self.rx.try_recv().ok()
    }
}

impl Client {
    /// Sends a stream-opening request. The stream is registered before the
    /// frame is written, so no item can arrive unrouted. `ordered` sends it
    /// as a `RequestNow`. Items may arrive before the response.
    ///
    /// # Errors
    /// `request` opens no stream (nothing is written), is oversize or the
    /// connection has ended.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request_stream(
        &self,
        request: Request,
        ordered: bool,
    ) -> Result<
        (
            impl Future<Output = Response> + Send + 'static,
            StreamReceiver,
        ),
        String,
    > {
        let (otx, orx) = oneshot::channel();
        let done: Completion = Box::new(move |r| {
            let _ = otx.send(r);
        });
        let receiver = self.open_stream(&request, ordered, done)?;
        Ok((answer(Ok(orx)), receiver))
    }

    /// The blocking form of an ordered stream-opening request, for the sync
    /// commands that start a watch. Not for async code. The receiver is
    /// `None` when the request could not be sent, or got no answer in time
    /// (the stream is then closed again).
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn request_stream_now_blocking(
        &self,
        request: Request,
        timeout: Duration,
    ) -> (Response, Option<StreamReceiver>) {
        let (tx, rx) = std_mpsc::channel();
        let done: Completion = Box::new(move |r| {
            let _ = tx.send(r);
        });
        let receiver = match self.open_stream(&request, true, done) {
            Ok(r) => r,
            Err(e) => return (Err(e), None),
        };
        match wait_blocking(&rx, timeout) {
            Err(timed_out) => (Err(timed_out.into()), None),
            Ok(response) if matches!(&response, Err(e) if e == CONNECTION_CLOSED) => {
                (response, None)
            }
            Ok(response) => (response, Some(receiver)),
        }
    }

    fn open_stream(
        &self,
        request: &Request,
        ordered: bool,
        done: Completion,
    ) -> Result<StreamReceiver, String> {
        if request.stream_kind().is_none() {
            return Err("request does not open a stream".to_string());
        }
        let kind = if ordered {
            FrameKind::RequestNow
        } else {
            FrameKind::Request
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let (id, token) = self.send_request(kind, request, done, Some(Sink::Items(tx)))?;
        Ok(StreamReceiver {
            rx,
            _guard: CloseGuard::new(self.downgrade(), id, token),
        })
    }
}
