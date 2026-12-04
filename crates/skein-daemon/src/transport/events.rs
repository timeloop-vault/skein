//! The event subscription over the socket (#796): one live subscription per
//! connection, its channel carrying `Event` frames after the response.
//!
//! The response must reach the writer BEFORE any event of the subscription,
//! but the sink starts delivering the moment `subscribe_live` registers the
//! subscriber. So the subscriber starts `Buffering`: events that arrive are
//! kept, in order, and `open` flushes them behind the response and switches to
//! `Open`, under the same lock `deliver` takes, so order is preserved.

use std::sync::Arc;

use parking_lot::Mutex;
use skein_proto::wire::{FrameKind, MAX_FRAME_LEN, Subscribe, encode_response};
use skein_proto::{LoggedEvent, Reply};
use tokio::sync::OwnedSemaphorePermit;

use super::outgoing::{Outbox, fit};
use super::streams::{Entry, Table};
use crate::event_seq::{EventSubscriber, SeqEventSink, SubscriptionId};

enum Phase {
    /// Registered, response not queued yet: events wait here.
    Buffering(Vec<Vec<u8>>),
    Open,
    /// Ended: nothing more is queued.
    Closed,
}

/// Turns the sink's deliveries into `Event` frames of one channel.
pub(super) struct SocketSubscriber {
    channel: u32,
    outbox: Arc<Outbox>,
    phase: Mutex<Phase>,
}

impl SocketSubscriber {
    fn new(channel: u32, outbox: Arc<Outbox>) -> Arc<Self> {
        Arc::new(Self {
            channel,
            outbox,
            phase: Mutex::new(Phase::Buffering(Vec::new())),
        })
    }

    /// The response is queued: flush what waited and deliver directly.
    fn open(&self) {
        let mut phase = self.phase.lock();
        if let Phase::Buffering(held) = std::mem::replace(&mut *phase, Phase::Open) {
            for body in held {
                let _ = self
                    .outbox
                    .send_stream(FrameKind::Event, self.channel, body);
            }
        }
    }

    /// Queues the one `StreamEnd` and stops delivery.
    fn end(&self) {
        let mut phase = self.phase.lock();
        if matches!(*phase, Phase::Closed) {
            return;
        }
        *phase = Phase::Closed;
        let _ = self
            .outbox
            .send_stream(FrameKind::StreamEnd, self.channel, Vec::new());
    }
}

impl EventSubscriber for SocketSubscriber {
    fn deliver(&self, event: &LoggedEvent) -> bool {
        let Ok(body) = serde_json::to_vec(event) else {
            return true;
        };
        if body.len() > MAX_FRAME_LEN as usize {
            tracing::warn!(
                seq = event.seq,
                event = %event.event,
                len = body.len(),
                "event exceeds the frame limit, not sent to a socket client"
            );
            return true;
        }
        let mut phase = self.phase.lock();
        match &mut *phase {
            Phase::Buffering(held) => {
                held.push(body);
                !self.outbox.is_dead()
            }
            Phase::Open => self
                .outbox
                .send_stream(FrameKind::Event, self.channel, body)
                .is_ok(),
            Phase::Closed => false,
        }
    }
}

/// The subscription a connection holds, for its `StreamClose` and teardown.
pub(super) struct LiveSub {
    channel: u32,
    id: SubscriptionId,
    subscriber: Arc<SocketSubscriber>,
}

impl LiveSub {
    pub(super) fn channel(&self) -> u32 {
        self.channel
    }

    /// Unsubscribes and sends the `StreamEnd`.
    pub(super) fn close(self, events: &SeqEventSink) {
        events.unsubscribe(self.id);
        self.subscriber.end();
    }
}

/// Handles one `Subscribe` frame inline in the read loop. Always answers on
/// `channel`; the `StreamEnd` follows at once when refused, otherwise on
/// close. A channel already in use gets the error and no `StreamEnd` (that
/// one belongs to the stream that owns the channel).
pub(super) fn subscribe(
    events: &SeqEventSink,
    outbox: &Arc<Outbox>,
    table: &Table,
    live: &mut Option<LiveSub>,
    channel: u32,
    payload: &[u8],
    permit: OwnedSemaphorePermit,
) {
    let refuse = |message: String, end: bool, permit: OwnedSemaphorePermit| {
        let (kind, body) = encode_response(&Err(message));
        outbox.send_response(kind, channel, body, permit);
        if end {
            let _ = outbox.send_stream(FrameKind::StreamEnd, channel, Vec::new());
        }
    };
    if !table.is_free(channel) {
        return refuse(
            format!("channel {channel} already has an open stream or subscription"),
            false,
            permit,
        );
    }
    if live.is_some() {
        return refuse(
            "this connection already has an event subscription".to_owned(),
            true,
            permit,
        );
    }
    let request: Subscribe = match serde_json::from_slice(payload) {
        Ok(r) => r,
        Err(e) => return refuse(format!("malformed subscribe: {e}"), true, permit),
    };

    let subscriber = SocketSubscriber::new(channel, Arc::clone(outbox));
    let (replay, id) = events.subscribe_live(
        &request.instance_id,
        request.since,
        Arc::clone(&subscriber) as Arc<dyn EventSubscriber>,
    );
    let answer = match serde_json::to_value(&replay) {
        Ok(v) => Ok(Reply::Json(v)),
        Err(e) => Err(format!("unserializable replay: {e}")),
    };
    let encoded = encode_response(&answer);
    let failed = answer.is_err() || encoded.1.len() > MAX_FRAME_LEN as usize;
    let (kind, body) = fit(encoded);
    if failed {
        // Nothing was subscribed after all: the error, then the one end.
        events.unsubscribe(id);
        outbox.send_response(kind, channel, body, permit);
        subscriber.end();
        return;
    }
    table.claim(channel, Entry::Subscription);
    outbox.send_response(kind, channel, body, permit);
    subscriber.open();
    *live = Some(LiveSub {
        channel,
        id,
        subscriber,
    });
}
