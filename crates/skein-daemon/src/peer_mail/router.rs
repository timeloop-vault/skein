//! The sending side of mail between linked daemons: a message is written to
//! `mail_outbox`, tried once while the caller waits, and drained in order
//! whenever the link is live.
//!
//! A lane is (destination daemon, recipient as given). `coordinator` is the
//! only owner of lane state and the only inserter of rows: everything reaches
//! it as an event on one channel, so a signal that arrives while it is busy is
//! looked at afterwards. `attempt` is the one path that sends.

use std::sync::Arc;
use std::time::Duration;

use skein_proto::peer::PeerMailDelivered;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

use super::PeerMailTransport;
use crate::db::{Database, NewOutboxMessage};
use crate::review::now_ms;

mod attempt;
mod coordinator;
mod lanes;

#[cfg(test)]
mod tests;

/// How long a message may wait, from the send.
const EXPIRY_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The router's waits; tests shorten them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timings {
    /// Waits between the attempts of a lane's head; the last repeats.
    pub backoff: Vec<Duration>,
    /// The deadline of the attempt a sender waits for.
    pub inline_timeout: Duration,
    /// The deadline of an attempt from the queue.
    pub attempt_timeout: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            backoff: [1, 2, 5, 10, 30].map(Duration::from_secs).to_vec(),
            inline_timeout: Duration::from_secs(3),
            attempt_timeout: Duration::from_secs(30),
        }
    }
}

/// A message to send. The caller has checked the link, the limits and the
/// rate. No `Debug`: the body and the names stay out of logs.
#[derive(Clone, Default)]
pub struct NewSend {
    pub to_daemon_id: String,
    /// The recipient as given, without the daemon.
    pub to_id: String,
    pub from_room_id: String,
    pub from_harness_id: Option<String>,
    pub from_room_name: Option<String>,
    pub from_harness_name: Option<String>,
    pub body: String,
}

/// What became of a message by the time `send` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered {
        message_id: String,
        delivered: PeerMailDelivered,
    },
    /// In the outbox; the router goes on trying.
    Queued { message_id: String },
    /// A final refusal of the inline attempt; the row is `failed`.
    Refused {
        message_id: String,
        code: &'static str,
    },
}

/// Nothing was queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    Db(String),
    /// The router is stopped.
    Stopped,
}

type Reply = oneshot::Sender<Result<SendOutcome, SendError>>;

/// Queues and delivers mail for linked daemons. Dropping it stops it.
pub struct MailRouter {
    events: mpsc::UnboundedSender<coordinator::Event>,
    stop: watch::Sender<bool>,
}

impl MailRouter {
    /// Sends work at once; what an earlier run left queued waits for
    /// [`Self::start`].
    #[must_use]
    pub fn new(
        db: Arc<Database>,
        transport: Arc<dyn PeerMailTransport>,
        runtime: Handle,
        timings: Timings,
    ) -> Self {
        let (events, received) = mpsc::unbounded_channel();
        let (stop, stopped) = watch::channel(false);
        let coordinator =
            coordinator::Coordinator::new(db, transport, timings, runtime, events.clone(), stopped);
        coordinator.spawn(received);
        Self { events, stop }
    }

    /// Drains what is queued for the daemons that are live.
    pub fn start(&self) {
        let _ = self.events.send(coordinator::Event::Start);
    }

    /// The link to `daemon_id` became live. Call it after `is_live` answers
    /// true. Never blocks.
    pub fn wake_live(&self, daemon_id: &str) {
        let _ = self
            .events
            .send(coordinator::Event::Live(daemon_id.to_owned()));
    }

    /// For good: no attempt starts and the running ones are cut off.
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// Queues the message and, if it is next in line on a live link, waits
    /// for one attempt. Dropping the future cancels neither.
    ///
    /// # Errors
    /// [`SendError`]: nothing was queued.
    pub async fn send(&self, send: NewSend) -> Result<SendOutcome, SendError> {
        if *self.stop.borrow() {
            return Err(SendError::Stopped);
        }
        let created_ms = now_ms();
        let message = NewOutboxMessage {
            id: Uuid::new_v4().to_string(),
            to_daemon_id: send.to_daemon_id,
            to_id: send.to_id,
            from_room_id: send.from_room_id,
            from_harness_id: send.from_harness_id,
            from_room_name: send.from_room_name,
            from_harness_name: send.from_harness_name,
            body: send.body,
            created_ms,
            expires_ms: created_ms.saturating_add(EXPIRY_MS),
        };
        let (reply, answer) = oneshot::channel();
        self.events
            .send(coordinator::Event::Send(Box::new(message), reply))
            .map_err(|_| SendError::Stopped)?;
        // A reply dropped unanswered means no row was inserted: from the insert
        // on, the coordinator answers `Queued` at worst.
        answer.await.unwrap_or(Err(SendError::Stopped))
    }
}
