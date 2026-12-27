//! The task that owns the lanes. It inserts the rows and starts the attempts,
//! one event at a time, so no lane can be taken between a row's insert and the
//! choice of what to do with it.

use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::attempt::{Recorded, attempt, blocking, stopped};
use super::lanes::{LaneKey, Lanes};
use super::{Reply, SendError, SendOutcome, Timings};
use crate::db::{Database, MailOutboxRow, NewOutboxMessage};
use crate::peer_mail::PeerMailTransport;

pub(super) enum Event {
    Start,
    Live(String),
    Send(Box<NewOutboxMessage>, Reply),
    /// An attempt ended; `started` is what [`Lanes::start`] returned.
    Done {
        key: LaneKey,
        started: u64,
        moved: bool,
    },
}

/// What a waiting sender is owed once its row is inserted: `Queued` at
/// worst, also when whoever holds this panics or is dropped.
struct Answer {
    reply: Option<Reply>,
    message_id: String,
}

impl Answer {
    fn send(mut self, outcome: SendOutcome) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(Ok(outcome));
        }
    }

    fn queued(self) {
        drop(self);
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(reply) = self.reply.take() {
            let message_id = std::mem::take(&mut self.message_id);
            let _ = reply.send(Ok(SendOutcome::Queued { message_id }));
        }
    }
}

/// Gives the lane back, also when the attempt's task panics.
struct Release {
    events: mpsc::UnboundedSender<Event>,
    key: LaneKey,
    started: u64,
    moved: bool,
}

impl Drop for Release {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Done {
            key: self.key.clone(),
            started: self.started,
            moved: self.moved,
        });
    }
}

pub(super) struct Coordinator {
    db: Arc<Database>,
    transport: Arc<dyn PeerMailTransport>,
    timings: Timings,
    runtime: Handle,
    events: mpsc::UnboundedSender<Event>,
    stop: watch::Receiver<bool>,
    lanes: Lanes,
    /// Set after a failed read: look at everything again then.
    rescan_at: Option<Instant>,
}

impl Coordinator {
    pub fn new(
        db: Arc<Database>,
        transport: Arc<dyn PeerMailTransport>,
        timings: Timings,
        runtime: Handle,
        events: mpsc::UnboundedSender<Event>,
        stop: watch::Receiver<bool>,
    ) -> Self {
        Self {
            db,
            transport,
            timings,
            runtime,
            events,
            stop,
            lanes: Lanes::default(),
            rescan_at: None,
        }
    }

    /// Runs on the runtime given to `new`, until stopped.
    pub fn spawn(self, received: mpsc::UnboundedReceiver<Event>) {
        self.runtime.clone().spawn(self.run(received));
    }

    async fn run(mut self, mut received: mpsc::UnboundedReceiver<Event>) {
        let mut stop = self.stop.clone();
        loop {
            let wake_at = self
                .lanes
                .next_retry()
                .into_iter()
                .chain(self.rescan_at)
                .min();
            let timer = async move {
                match wake_at {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            let event = tokio::select! {
                biased;
                () = stopped(&mut stop) => return,
                event = received.recv() => event,
                () = timer => None,
            };
            match event {
                Some(Event::Start) => self.scan().await,
                Some(Event::Live(daemon_id)) => {
                    self.lanes.wake(&daemon_id);
                    self.drain(&daemon_id).await;
                }
                Some(Event::Send(message, reply)) => self.take(*message, reply).await,
                Some(Event::Done {
                    key,
                    started,
                    moved,
                }) => {
                    let live = self.transport.is_live(&key.daemon_id);
                    let now = Instant::now();
                    let backoff = &self.timings.backoff;
                    self.lanes.finish(&key, started, moved, live, now, backoff);
                    self.drain(&key.daemon_id).await;
                }
                None => self.on_timer().await,
            }
        }
    }

    async fn on_timer(&mut self) {
        let now = Instant::now();
        for daemon_id in self.lanes.expire(now) {
            self.drain(&daemon_id).await;
        }
        if self.rescan_at.is_some_and(|at| at <= now) {
            self.rescan_at = None;
            self.scan().await;
        }
    }

    fn read_failed(&mut self, error: &str) {
        tracing::warn!(%error, "mail outbox not read");
        let wait = self.timings.backoff.last().copied();
        let at = Instant::now() + wait.unwrap_or(Duration::from_secs(30));
        // An earlier rescan stays: more failures must not push it away.
        self.rescan_at.get_or_insert(at);
    }

    /// Drains every daemon that has queued mail.
    async fn scan(&mut self) {
        match blocking(&self.db, Database::outbox_queued_daemons).await {
            Ok(daemons) => {
                for daemon_id in daemons {
                    self.drain(&daemon_id).await;
                }
            }
            Err(e) => self.read_failed(&e),
        }
    }

    async fn head(&mut self, key: &LaneKey) -> Option<MailOutboxRow> {
        let LaneKey { daemon_id, to_id } = key.clone();
        let read = move |db: &Database| db.oldest_queued_outbox_message(&daemon_id, &to_id);
        match blocking(&self.db, read).await {
            Ok(row) => row,
            Err(e) => {
                self.read_failed(&e);
                None
            }
        }
    }

    /// Starts the head of every lane of the daemon that may go now.
    async fn drain(&mut self, daemon_id: &str) {
        if !self.transport.is_live(daemon_id) {
            return;
        }
        let daemon = daemon_id.to_owned();
        let read = move |db: &Database| db.outbox_queued_recipients(&daemon);
        let queued = match blocking(&self.db, read).await {
            Ok(queued) => queued,
            Err(e) => return self.read_failed(&e),
        };
        for key in self.lanes.pick(daemon_id, &queued) {
            if let Some(row) = self.head(&key).await {
                self.spawn_attempt(key, row, self.timings.attempt_timeout, None);
            }
        }
    }

    /// Queues a sender's message, and tries it at once if it is next in line.
    async fn take(&mut self, message: NewOutboxMessage, reply: Reply) {
        let key = LaneKey {
            daemon_id: message.to_daemon_id.clone(),
            to_id: message.to_id.clone(),
        };
        let message_id = message.id.clone();
        let id = message_id.clone();
        // The `Answer` is made with the row, so none exists without it.
        let insert = move |db: &Database| {
            Ok(match db.insert_outbox_message(&message) {
                Ok(()) => Ok(Answer {
                    reply: Some(reply),
                    message_id: id,
                }),
                Err(e) => Err((reply, e)),
            })
        };
        let answer = match blocking(&self.db, insert).await {
            Ok(Ok(answer)) => answer,
            Ok(Err((reply, e))) => {
                let _ = reply.send(Err(SendError::Db(e)));
                return;
            }
            // The insert panicked and took the reply with it.
            Err(error) => return tracing::warn!(%error, "mail not queued"),
        };
        if self.lanes.is_free(&key)
            && self.transport.is_live(&key.daemon_id)
            && let Some(row) = self.head(&key).await
            && row.message.id == message_id
        {
            let timeout = self.timings.inline_timeout;
            self.spawn_attempt(key, row, timeout, Some(answer));
            return;
        }
        answer.queued();
        // Something older may be free to go.
        self.drain(&key.daemon_id).await;
    }

    fn spawn_attempt(
        &mut self,
        key: LaneKey,
        row: MailOutboxRow,
        timeout: Duration,
        answer: Option<Answer>,
    ) {
        let mut release = Release {
            events: self.events.clone(),
            started: self.lanes.start(&key),
            key,
            moved: false,
        };
        let db = Arc::clone(&self.db);
        let transport = Arc::clone(&self.transport);
        let stop = self.stop.clone();
        let message_id = row.message.id.clone();
        self.runtime.spawn(async move {
            let recorded = attempt(&db, &transport, row, timeout, stop).await;
            release.moved = recorded != Recorded::Queued;
            // Before the answer, so the sender's next message finds the lane free.
            drop(release);
            if let Some(answer) = answer {
                answer.send(match recorded {
                    Recorded::Delivered(delivered) => SendOutcome::Delivered {
                        message_id,
                        delivered,
                    },
                    Recorded::Failed(code) => SendOutcome::Refused { message_id, code },
                    Recorded::Queued | Recorded::Gone => SendOutcome::Queued { message_id },
                });
            }
        });
    }
}
