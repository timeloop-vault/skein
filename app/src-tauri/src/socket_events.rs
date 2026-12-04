//! The daemon's event stream, forwarded into the app's event sink (#796).
//!
//! `subscribe_into` subscribes over a connected `skein_client::Client`,
//! replays what the app missed into the sink in seq order, then keeps
//! forwarding live events from a spawned task. What happens when the
//! connection is lost (reconnect, resubscribe with the returned seq) and the
//! re-read of the snapshots after a gap (rooms, phase snapshot, mail, review
//! counts) belong to the cutover, #800; this module only reports `gap` and
//! the last seq forwarded.

use skein_client::Client;
use skein_daemon::event_sink::SharedEventSink;
use skein_proto::events::Replay;

/// What a subscribe answered: the daemon's seq to continue from, and whether
/// the client must re-read its snapshots (rooms, phase snapshot, mail,
/// review counts).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "nothing subscribes until the cutover, #800")
)]
pub(crate) struct Subscribed {
    /// The seq the replay ended at (the daemon's current seq on a gap).
    pub seq: u64,
    /// `since` could not be replayed; nothing was.
    pub gap: bool,
    /// Forwards live events; yields the last seq forwarded (the replay's
    /// `seq` if none) when the stream ends, i.e. the connection was lost.
    pub task: tokio::task::JoinHandle<u64>,
}

/// Subscribes to the daemon's events after `since` and emits them into `sink`.
///
/// # Errors
/// The daemon refused, answered something undecodable, or the connection
/// ended.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "nothing subscribes until the cutover, #800")
)]
pub(crate) async fn subscribe_into(
    client: &Client,
    instance_id: &str,
    since: u64,
    sink: SharedEventSink,
    runtime: &tokio::runtime::Handle,
) -> Result<Subscribed, String> {
    let (replay, mut receiver) = client.subscribe(instance_id, since).await?;
    let (mut last, gap) = match replay {
        Replay::Events { events, seq } => {
            let mut last = seq;
            for event in events {
                last = last.max(event.seq);
                if let Err(e) = sink.emit_json(&event.event, event.payload) {
                    tracing::warn!("replayed event {} not emitted: {e}", event.event);
                }
            }
            (last, false)
        }
        Replay::Gap { seq } => (seq, true),
    };
    let seq = last;
    let task = runtime.spawn(async move {
        while let Some(event) = receiver.recv().await {
            last = event.seq;
            if let Err(e) = sink.emit_json(&event.event, event.payload) {
                tracing::warn!("event {} not emitted: {e}", event.event);
            }
        }
        last
    });
    Ok(Subscribed { seq, gap, task })
}

#[cfg(test)]
mod tests;
