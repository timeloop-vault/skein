//! Where a per-call stream of items is delivered. (#578, #575)
//!
//! The per-call counterpart of [`EventSink`](crate::event_sink::EventSink)
//! (#577): `EventSink` carries broadcast events, a `StreamSink` carries the
//! stream one command opens (PTY output, harness events, watcher ticks).
//! The Tauri implementation lives in `tauri_stream_sink.rs` and a network
//! transport implements the same trait later. This module deliberately
//! imports nothing from `tauri`. Each call site decides what a failed send
//! means: some stop their producer, some ignore it.

/// One per-call stream from server to client (PTY output, harness events,
/// watcher ticks).
pub trait StreamSink<T>: Send + Sync + 'static {
    /// # Errors
    /// The receiver is gone, or the item could not be delivered.
    fn send(&self, item: T) -> Result<(), String>;

    /// Runs `hook` once when the receiver's side is torn down without the
    /// daemon having dropped the sink: a socket connection ending, or the
    /// client closing the stream (#800). The hook must not wait for the sink
    /// to be dropped. A sink with no such event (the default) never runs it.
    fn on_close(&self, hook: Box<dyn FnOnce() + Send>) {
        drop(hook);
    }

    /// Which client connection opened this stream, and when; `None` for an
    /// in-process sink (#886).
    fn client_view(&self) -> Option<ClientView> {
        None
    }
}

/// Where a stream came from: the identity and the arrival order the frame
/// hub uses to tell a view a client replaced from one it did not (#886).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientView {
    /// The socket connection, unique within the process.
    pub client: u64,
    /// The order in which this stream was opened on that connection, taken
    /// when the request frame arrived (higher = later).
    pub order: u64,
}

/// A boxed sink is a sink, so a dispatcher can pass the client's stream on.
impl<T: 'static> StreamSink<T> for Box<dyn StreamSink<T>> {
    fn send(&self, item: T) -> Result<(), String> {
        (**self).send(item)
    }

    fn on_close(&self, hook: Box<dyn FnOnce() + Send>) {
        (**self).on_close(hook);
    }

    fn client_view(&self) -> Option<ClientView> {
        (**self).client_view()
    }
}
