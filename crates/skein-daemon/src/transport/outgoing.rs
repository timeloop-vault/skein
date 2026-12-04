//! The outgoing side of one connection (#796): one queue, one writer task,
//! so frames never interleave.
//!
//! Why ONE unbounded queue and not a bounded one for responses plus an
//! unbounded one for streams: the guarantees (a subscription's response
//! before its first event, `StreamEnd` last on a channel, items in `send`
//! order) are all statements about FIFO order, and two queues drained by a
//! `select!` cannot keep them. Backpressure is kept by other means:
//!
//! - **Responses**: the request's permit (see `connection`) travels WITH the
//!   queued response and is released only when the writer has written it, so
//!   at most `MAX_IN_FLIGHT` responses are unanswered or unwritten; the queue
//!   cannot be flooded by responses, and a stalled writer stops the read loop.
//! - **Stream items, events and `StreamEnd`**: their producers (a PTY reader
//!   thread, the watcher, the event sink) must never block, so they enqueue
//!   without waiting, and the bytes queued for this connection are counted.
//!   Past [`MAX_STREAM_BACKLOG`] the connection is closed, because the
//!   alternative is memory growing without bound or a stalled PTY.

use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;
use skein_proto::Response;
use skein_proto::wire::{FrameKind, HEADER_LEN, MAX_FRAME_LEN, encode_response};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::{OwnedSemaphorePermit, watch};

use super::frame_io::write_frame;

/// Bytes of stream frames one connection may have queued, unwritten.
pub(super) const MAX_STREAM_BACKLOG: usize = 64 * 1024 * 1024;

/// One frame on its way to the writer.
pub(super) struct Item {
    kind: FrameKind,
    channel: u32,
    body: Vec<u8>,
    /// Held until the frame is written (responses only).
    permit: Option<OwnedSemaphorePermit>,
    /// Bytes counted against the backlog (stream frames only).
    counted: usize,
}

/// The shared handle to a connection's queue; sinks and subscribers hold it
/// as an `Arc`, so it stays cheap and dead after the connection ends.
pub(super) struct Outbox {
    tx: Mutex<Option<UnboundedSender<Item>>>,
    queued: AtomicUsize,
    cap: usize,
    /// `true` once the connection is gone or overran: nothing more is queued.
    dead: watch::Sender<bool>,
}

impl Outbox {
    pub(super) fn new(cap: usize) -> (Self, UnboundedReceiver<Item>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let outbox = Self {
            tx: Mutex::new(Some(tx)),
            queued: AtomicUsize::new(0),
            cap,
            dead: watch::channel(false).0,
        };
        (outbox, rx)
    }

    /// A receiver that sees `true` when the connection must be closed.
    pub(super) fn watch_dead(&self) -> watch::Receiver<bool> {
        self.dead.subscribe()
    }

    pub(super) fn is_dead(&self) -> bool {
        *self.dead.borrow()
    }

    /// Marks the connection dead; sinks and subscribers fail from now on.
    pub(super) fn kill(&self) {
        self.dead.send_replace(true);
    }

    /// No more frames will be queued; the writer drains what is there and
    /// shuts its half down.
    pub(super) fn finish(&self) {
        self.tx.lock().take();
    }

    /// Queues a response, with the permit its request holds.
    pub(super) fn send_response(
        &self,
        kind: FrameKind,
        channel: u32,
        body: Vec<u8>,
        permit: OwnedSemaphorePermit,
    ) {
        // A failed send drops the item, and the permit with it.
        let _ = self.push(Item {
            kind,
            channel,
            body,
            permit: Some(permit),
            counted: 0,
        });
    }

    /// Queues a stream frame without ever waiting. The caller has checked the
    /// frame limit.
    ///
    /// # Errors
    /// The connection is gone, or this frame overran the backlog (which also
    /// closes the connection).
    pub(super) fn send_stream(
        &self,
        kind: FrameKind,
        channel: u32,
        body: Vec<u8>,
    ) -> Result<(), String> {
        if self.is_dead() {
            return Err("connection closed".to_owned());
        }
        let counted = HEADER_LEN + body.len();
        let backlog = self.queued.fetch_add(counted, Ordering::AcqRel) + counted;
        if backlog > self.cap {
            self.queued.fetch_sub(counted, Ordering::AcqRel);
            tracing::warn!(
                backlog,
                cap = self.cap,
                "socket client is too slow, closing its connection"
            );
            self.kill();
            return Err("connection closed: backlog exceeded".to_owned());
        }
        self.push(Item {
            kind,
            channel,
            body,
            permit: None,
            counted,
        })
    }

    fn push(&self, item: Item) -> Result<(), String> {
        let counted = item.counted;
        let sent = match &*self.tx.lock() {
            Some(tx) => tx.send(item).is_ok(),
            None => false,
        };
        if sent {
            Ok(())
        } else {
            self.queued.fetch_sub(counted, Ordering::AcqRel);
            Err("connection closed".to_owned())
        }
    }

    fn written(&self, counted: usize) {
        self.queued.fetch_sub(counted, Ordering::AcqRel);
    }
}

/// A response too long for one frame becomes an error response.
pub(super) fn fit((kind, body): (FrameKind, Vec<u8>)) -> (FrameKind, Vec<u8>) {
    if u32::try_from(body.len()).is_ok_and(|n| n <= MAX_FRAME_LEN) {
        return (kind, body);
    }
    let too_long: Response = Err(format!(
        "response of {} bytes exceeds the {MAX_FRAME_LEN} byte frame limit",
        body.len()
    ));
    encode_response(&too_long)
}

/// The one writer of a connection. Ends when the queue is finished and
/// drained, or when a write fails (then the connection is marked dead and
/// the rest of the queue, permits included, is dropped with the receiver).
pub(super) async fn write_loop<W>(
    mut writer: W,
    mut rx: UnboundedReceiver<Item>,
    outbox: std::sync::Arc<Outbox>,
) where
    W: AsyncWrite + Unpin,
{
    while let Some(item) = rx.recv().await {
        let result = write_frame(&mut writer, item.kind, item.channel, &item.body).await;
        outbox.written(item.counted);
        drop(item.permit);
        if let Err(e) = result {
            tracing::debug!(error = %e, "socket write failed, closing");
            outbox.kill();
            return;
        }
    }
    let _ = tokio::time::timeout(super::shutdown::WRITER_CLOSE_TIMEOUT, writer.shutdown()).await;
}
