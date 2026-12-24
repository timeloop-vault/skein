//! The state the client handles and the reader task share: requests in
//! flight and open streams, keyed by channel id.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use skein_proto::wire::StreamItem;
use skein_proto::{LoggedEvent, Response};
use tokio::sync::{mpsc, watch};

/// The error of every request the connection ended under. Anything else is
/// the daemon's own answer.
pub const CONNECTION_CLOSED: &str = "daemon connection closed";

/// What runs when the answer to a request arrives (or the connection fails).
pub type Completion = Box<dyn FnOnce(Response) + Send>;

/// Where a stream's frames go.
pub enum Sink {
    Items(mpsc::UnboundedSender<StreamItem>),
    Events(mpsc::UnboundedSender<LoggedEvent>),
    /// Nobody listens any more (the receiver was dropped and `StreamClose`
    /// sent); frames are dropped until `StreamEnd`.
    Closed,
}

/// An open stream or subscription. It holds its channel id until the daemon
/// sends `StreamEnd`, whatever happened to the request that opened it.
pub struct Slot {
    pub sink: Sink,
    /// Tells apart two streams that used the same id one after the other.
    pub token: u64,
}

pub struct State {
    pending: HashMap<u32, Completion>,
    pub streams: HashMap<u32, Slot>,
    next_id: u32,
    next_token: u64,
    pub closed: bool,
    /// Where incoming daemon calls go; set once by `take_calls`.
    pub calls: Option<mpsc::UnboundedSender<crate::calls::IncomingCall>>,
    pub calls_taken: bool,
}

/// State shared by the client handles and the reader and writer tasks.
pub struct Shared {
    state: Mutex<State>,
    closed_tx: watch::Sender<bool>,
}

impl Shared {
    pub fn new() -> Self {
        let (closed_tx, _) = watch::channel(false);
        Self {
            state: Mutex::new(State {
                pending: HashMap::new(),
                streams: HashMap::new(),
                next_id: 0,
                next_token: 0,
                closed: false,
                calls: None,
                calls_taken: false,
            }),
            closed_tx,
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn subscribe_closed(&self) -> watch::Receiver<bool> {
        self.closed_tx.subscribe()
    }

    /// Takes a free channel id for a request and registers it, with a stream
    /// slot when `sink` is given. The id is non-zero and neither in flight
    /// nor held by an open stream. Returns the id and the slot's token.
    ///
    /// # Errors
    /// The connection has already ended.
    pub fn register(
        &self,
        completion: Completion,
        sink: Option<Sink>,
    ) -> Result<(u32, u64), String> {
        let mut st = self.lock();
        if st.closed {
            return Err(CONNECTION_CLOSED.to_string());
        }
        let mut id = st.next_id;
        loop {
            id = id.wrapping_add(1);
            if id != 0 && !st.pending.contains_key(&id) && !st.streams.contains_key(&id) {
                break;
            }
        }
        st.next_id = id;
        st.next_token += 1;
        let token = st.next_token;
        st.pending.insert(id, completion);
        if let Some(sink) = sink {
            st.streams.insert(id, Slot { sink, token });
        }
        Ok((id, token))
    }

    /// Undoes [`register`](Self::register) for a frame that was never sent.
    pub fn unregister(&self, id: u32) {
        let mut st = self.lock();
        st.pending.remove(&id);
        st.streams.remove(&id);
    }

    /// Completes the request on `channel`, if one is waiting.
    pub fn complete(&self, channel: u32, response: Response) {
        let completion = self.lock().pending.remove(&channel);
        if let Some(completion) = completion {
            completion(response);
        } else {
            tracing::warn!("response on unknown channel {channel}, ignored");
        }
    }

    /// Hands a stream item to its receiver; drops it when nobody listens.
    pub fn route_item(&self, channel: u32, item: StreamItem) {
        let st = self.lock();
        match st.streams.get(&channel).map(|s| &s.sink) {
            Some(Sink::Items(tx)) => {
                let _ = tx.send(item);
            }
            Some(Sink::Closed) => {}
            Some(Sink::Events(_)) => {
                tracing::warn!("stream item on subscription channel {channel}, dropped");
            }
            None => tracing::warn!("stream item on unknown channel {channel}, dropped"),
        }
    }

    /// Hands an event to its receiver; drops it when nobody listens.
    pub fn route_event(&self, channel: u32, event: LoggedEvent) {
        let st = self.lock();
        match st.streams.get(&channel).map(|s| &s.sink) {
            Some(Sink::Events(tx)) => {
                let _ = tx.send(event);
            }
            Some(Sink::Closed) => {}
            Some(Sink::Items(_)) => {
                tracing::warn!("event on stream channel {channel}, dropped");
            }
            None => tracing::warn!("event on unknown channel {channel}, dropped"),
        }
    }

    /// The daemon ended a stream: its receiver sees the end and the id is
    /// free again.
    pub fn end_stream(&self, channel: u32) {
        let slot = self.lock().streams.remove(&channel);
        if slot.is_none() {
            tracing::warn!("stream end on unknown channel {channel}, ignored");
        }
    }

    /// Marks the connection ended and fails everything in flight: pending
    /// requests get an error, every stream and subscription ends.
    pub fn fail(&self) {
        let (drained, streams, calls) = {
            let mut st = self.lock();
            st.closed = true;
            let calls = st.calls.take();
            let pending: Vec<_> = st.pending.drain().collect();
            let streams: Vec<_> = st.streams.drain().collect();
            (pending, streams, calls)
        };
        drop(streams);
        drop(calls);
        for (_, completion) in drained {
            completion(Err(CONNECTION_CLOSED.to_string()));
        }
        self.closed_tx.send_replace(true);
    }
}
