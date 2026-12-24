//! The event subscription (#796): replay what a client missed, then the
//! live events on the same channel.

use std::future::Future;

use skein_proto::wire::{FrameKind, Subscribe};
use skein_proto::{LoggedEvent, Replay, Reply};
use tokio::sync::{mpsc, oneshot};

use crate::client::Client;
use crate::state::{CONNECTION_CLOSED, Completion, Sink};
use crate::streams::CloseGuard;

/// The live events of a subscription. `recv` returns `None` once the daemon
/// ends it or the connection fails. Dropping it asks the daemon to stop.
pub struct EventReceiver {
    rx: mpsc::UnboundedReceiver<LoggedEvent>,
    guard: CloseGuard,
}

impl EventReceiver {
    /// The next event, or `None` after the subscription ended.
    pub async fn recv(&mut self) -> Option<LoggedEvent> {
        self.rx.recv().await
    }

    /// Like [`recv`](Self::recv), parking the thread. Not for async code.
    pub fn blocking_recv(&mut self) -> Option<LoggedEvent> {
        self.rx.blocking_recv()
    }
}

impl Client {
    /// Subscribes to the daemon's events after `since`, as seen by the
    /// daemon instance `instance_id`. The request is queued when this is
    /// called. The answer is the replay (or a gap), and the receiver then
    /// yields live events in order.
    ///
    /// # Errors
    /// The future yields `Err` when the daemon refuses, answers something
    /// that is not a `Replay`, or the connection ends.
    pub fn subscribe(
        &self,
        instance_id: &str,
        since: u64,
    ) -> impl Future<Output = Result<(Replay, EventReceiver), String>> + Send + 'static {
        let queued = self.open_subscription(instance_id, since);
        async move {
            let (orx, mut receiver) = queued?;
            let answer = orx
                .await
                .unwrap_or_else(|_| Err(CONNECTION_CLOSED.to_string()));
            let value = match answer {
                Ok(Reply::Json(v)) => v,
                Ok(Reply::Bytes(_)) => return Err("subscribe answered with bytes".to_string()),
                Err(e) => {
                    // The daemon opened nothing, so there is nothing to close.
                    receiver.guard.disarm();
                    return Err(e);
                }
            };
            let replay: Replay =
                serde_json::from_value(value).map_err(|e| format!("undecodable replay: {e}"))?;
            Ok((replay, receiver))
        }
    }

    #[allow(clippy::type_complexity)]
    fn open_subscription(
        &self,
        instance_id: &str,
        since: u64,
    ) -> Result<(oneshot::Receiver<skein_proto::Response>, EventReceiver), String> {
        let payload = serde_json::to_vec(&Subscribe {
            instance_id: instance_id.to_string(),
            since,
        })
        .map_err(|e| format!("cannot encode subscribe: {e}"))?;
        let (otx, orx) = oneshot::channel();
        let done: Completion = Box::new(move |r| {
            let _ = otx.send(r);
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let (id, token) =
            self.inner
                .open(FrameKind::Subscribe, &payload, done, Some(Sink::Events(tx)))?;
        Ok((
            orx,
            EventReceiver {
                rx,
                guard: CloseGuard::new(self.downgrade(), id, token),
            },
        ))
    }
}
