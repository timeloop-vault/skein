//! Per-call streams over the socket (#796): the channel table of one
//! connection and [`SocketSink`], the `StreamSink` a streaming command gets.
//!
//! A stream is one channel. Items go out as `StreamJson` / `StreamBytes`; the
//! LAST frame on the channel is exactly one `StreamEnd`, sent when the daemon
//! drops the sink or at once when the client sends `StreamClose`. Both paths
//! go through [`StreamState::end`], which flips `ended` under the same lock
//! `send` queues under, so nothing can be queued after the `StreamEnd`.

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use skein_proto::streams::PtyEvent;
use skein_proto::structured::StructuredStreamItem;
use skein_proto::wire::{
    FrameKind, MAX_FRAME_LEN, StreamItem, StreamKind, WireError, encode_json_item, encode_pty_event,
};

use super::outgoing::Outbox;
use crate::dispatch::ClientStream;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_events_opencode::OpencodeEvent;
use crate::stream_sink::{ClientView, StreamSink};

/// What a channel of one connection is in use for.
pub(super) enum Entry {
    Stream(Arc<StreamState>),
    /// The connection's live event subscription (owned by the read loop).
    Subscription,
}

/// The channels of one connection that have a stream or a subscription.
pub(super) struct Table {
    channels: Mutex<HashMap<u32, Entry>>,
    /// Unique per connection within the process (#886).
    client_id: u64,
    /// The next stream's arrival order on this connection (#886).
    next_order: AtomicU64,
}

impl Default for Table {
    fn default() -> Self {
        static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);
        Self {
            channels: Mutex::default(),
            client_id: NEXT_CLIENT.fetch_add(1, Ordering::Relaxed),
            next_order: AtomicU64::new(1),
        }
    }
}

impl Table {
    /// This connection's id (#983).
    pub(super) fn client_id(&self) -> u64 {
        self.client_id
    }

    /// Claims `channel` for `entry`; `false` when it is in use.
    pub(super) fn claim(&self, channel: u32, entry: Entry) -> bool {
        match self.channels.lock().entry(channel) {
            std::collections::hash_map::Entry::Occupied(_) => false,
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(entry);
                true
            }
        }
    }

    pub(super) fn is_free(&self, channel: u32) -> bool {
        !self.channels.lock().contains_key(&channel)
    }

    pub(super) fn remove(&self, channel: u32) -> Option<Entry> {
        self.channels.lock().remove(&channel)
    }

    /// Forgets every channel (the connection is gone; the outbox is dead, so
    /// the streams' later ends send nothing) and closes every stream, which
    /// runs the hooks the daemon left on their sinks (#800).
    pub(super) fn clear(&self) {
        let entries: Vec<Entry> = self.channels.lock().drain().map(|(_, e)| e).collect();
        for entry in entries {
            if let Entry::Stream(state) = entry {
                state.close();
            }
        }
    }
}

/// The close hook of one stream.
enum CloseHook {
    Unset,
    Set(Box<dyn FnOnce() + Send>),
    /// The stream was closed from this side; later hooks run at once.
    Closed,
}

/// One stream's shared state: the sink and the table both hold it.
pub(super) struct StreamState {
    outbox: Arc<Outbox>,
    table: Arc<Table>,
    channel: u32,
    /// Arrival order on the connection, assigned by `open` (#886).
    order: u64,
    ended: Mutex<bool>,
    hook: Mutex<CloseHook>,
}

impl StreamState {
    /// The receiver's side is gone (connection ended, or the client sent
    /// `StreamClose`): runs the daemon's hook, then ends the stream.
    pub(super) fn close(&self) {
        let prior = std::mem::replace(&mut *self.hook.lock(), CloseHook::Closed);
        if let CloseHook::Set(hook) = prior {
            hook();
        }
        self.end();
    }

    fn client_view(&self) -> ClientView {
        ClientView {
            client: self.table.client_id,
            order: self.order,
        }
    }

    fn set_hook(&self, hook: Box<dyn FnOnce() + Send>) {
        let mut slot = self.hook.lock();
        if matches!(*slot, CloseHook::Closed) {
            drop(slot);
            hook();
        } else {
            *slot = CloseHook::Set(hook);
        }
    }

    fn send(&self, item: StreamItem) -> Result<(), String> {
        let kind = item.kind();
        let body = item.into_payload();
        if body.len() > MAX_FRAME_LEN as usize {
            return Err(format!(
                "stream item of {} bytes exceeds the {MAX_FRAME_LEN} byte frame limit",
                body.len()
            ));
        }
        let ended = self.ended.lock();
        if *ended {
            return Err("stream closed".to_owned());
        }
        // Queued under the lock: `end` cannot slip in between.
        self.outbox.send_stream(kind, self.channel, body)
    }

    /// Ends the stream once: forgets the channel and queues the `StreamEnd`.
    pub(super) fn end(&self) {
        let mut ended = self.ended.lock();
        if *ended {
            return;
        }
        *ended = true;
        // Only this state's own entry can be there: a channel is claimed
        // again only after its entry was removed, which happens here.
        self.table.remove(self.channel);
        let _ = self
            .outbox
            .send_stream(FrameKind::StreamEnd, self.channel, Vec::new());
    }
}

/// The sink of one stream. Dropping it ends the stream.
pub(super) struct SocketSink<T> {
    state: Arc<StreamState>,
    encode: fn(&T) -> Result<StreamItem, WireError>,
    _item: PhantomData<fn(&T)>,
}

impl<T: 'static> StreamSink<T> for SocketSink<T> {
    fn send(&self, item: T) -> Result<(), String> {
        let encoded = (self.encode)(&item).map_err(|e| e.to_string())?;
        self.state.send(encoded)
    }

    fn on_close(&self, hook: Box<dyn FnOnce() + Send>) {
        self.state.set_hook(hook);
    }

    fn client_view(&self) -> Option<ClientView> {
        Some(self.state.client_view())
    }
}

impl<T> Drop for SocketSink<T> {
    fn drop(&mut self) {
        self.state.end();
    }
}

#[allow(clippy::unnecessary_wraps, reason = "has the encoder fn-pointer type")]
fn encode_pty(event: &PtyEvent) -> Result<StreamItem, WireError> {
    Ok(encode_pty_event(event))
}

fn sink<T: 'static>(
    state: Arc<StreamState>,
    encode: fn(&T) -> Result<StreamItem, WireError>,
) -> Box<dyn StreamSink<T>> {
    Box::new(SocketSink {
        state,
        encode,
        _item: PhantomData,
    })
}

/// Opens the stream a request asked for on `channel`: the `ClientStream` to
/// pass the handler. `Err` when the channel is in use (nothing was opened).
pub(super) fn open(
    kind: StreamKind,
    channel: u32,
    outbox: &Arc<Outbox>,
    table: &Arc<Table>,
) -> Result<ClientStream, String> {
    let state = Arc::new(StreamState {
        outbox: Arc::clone(outbox),
        table: Arc::clone(table),
        channel,
        order: table.next_order.fetch_add(1, Ordering::Relaxed),
        ended: Mutex::new(false),
        hook: Mutex::new(CloseHook::Unset),
    });
    if !table.claim(channel, Entry::Stream(Arc::clone(&state))) {
        // Never opened, so it must not send an end: the other stream owns
        // the channel.
        *state.ended.lock() = true;
        return Err(format!(
            "channel {channel} already has an open stream or subscription"
        ));
    }
    Ok(match kind {
        StreamKind::Unit => ClientStream::Unit(sink(state, encode_json_item::<()>)),
        StreamKind::Pty => ClientStream::Pty(sink(state, encode_pty)),
        StreamKind::Claude => ClientStream::Claude(sink(state, encode_json_item::<ClaudeEvent>)),
        StreamKind::Opencode => {
            ClientStream::Opencode(sink(state, encode_json_item::<OpencodeEvent>))
        }
        StreamKind::Structured => {
            ClientStream::Structured(sink(state, encode_json_item::<StructuredStreamItem>))
        }
    })
}
