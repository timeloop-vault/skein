//! The task that owns the lanes. It inserts the rows and starts the attempts,
//! one event at a time, so no lane can be taken between a row's insert and the
//! choice of what to do with it. It also decides when rows are swept, so no
//! sweep ends a row whose attempt is in flight.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::attempt::{Recorded, attempt, blocking, stopped};
use super::lanes::{LaneKey, Lanes};
use super::sweep::{self, Ended};
use super::{EXPIRY_MS, Reply, SendError, SendOutcome, Timings};
use crate::db::{Database, MailOutboxRow, NewOutboxMessage, OutboxEnd, OutboxInsert};
use crate::peer_mail::{PeerMailTransport, SenderInbox, notice};
use crate::review::now_ms;

pub(super) enum Event {
    Start,
    Live(String),
    Unlinked(String),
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
    inbox: Arc<dyn SenderInbox>,
    timings: Timings,
    runtime: Handle,
    events: mpsc::UnboundedSender<Event>,
    stop: watch::Receiver<bool>,
    lanes: Lanes,
    /// Set after a failed read: look at everything again then.
    rescan_at: Option<Instant>,
    /// `None` until started.
    sweep_at: Option<Instant>,
    /// Daemons that may have lost their link and still have queued mail.
    suspects: HashSet<String>,
}

impl Coordinator {
    pub fn new(
        db: Arc<Database>,
        transport: Arc<dyn PeerMailTransport>,
        inbox: Arc<dyn SenderInbox>,
        timings: Timings,
        runtime: Handle,
        events: mpsc::UnboundedSender<Event>,
        stop: watch::Receiver<bool>,
    ) -> Self {
        Self {
            db,
            transport,
            inbox,
            timings,
            runtime,
            events,
            stop,
            lanes: Lanes::default(),
            rescan_at: None,
            sweep_at: None,
            suspects: HashSet::new(),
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
                .chain(self.sweep_at)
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
                Some(Event::Start) => {
                    self.sweep_at = Some(Instant::now() + self.timings.sweep_interval);
                    self.scan().await;
                }
                Some(Event::Unlinked(daemon_id)) => {
                    self.suspects.insert(daemon_id);
                    self.end_unlinked().await;
                }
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
                    if self.suspects.contains(&key.daemon_id) {
                        self.end_unlinked().await;
                    }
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
        if self.sweep_at.is_some_and(|at| at <= now) {
            self.sweep_at = Some(now + self.timings.sweep_interval);
            self.sweep().await;
        }
    }

    fn read_failed(&mut self, error: &str) {
        tracing::warn!(%error, "mail outbox not read");
        let wait = self.timings.backoff.last().copied();
        let at = Instant::now() + wait.unwrap_or(Duration::from_secs(30));
        // An earlier rescan stays: more failures must not push it away.
        self.rescan_at.get_or_insert(at);
    }

    /// Looks at everything: every daemon that has queued mail may have been
    /// unlinked, and may have mail that can go.
    async fn scan(&mut self) {
        match blocking(&self.db, Database::outbox_queued_daemons).await {
            Ok(daemons) => {
                self.suspects.extend(daemons.iter().cloned());
                self.sweep().await;
                for daemon_id in daemons {
                    self.dispatch(&daemon_id).await;
                }
            }
            Err(e) => self.read_failed(&e),
        }
    }

    /// Ends what is unlinked or expired, lets what was behind an expired
    /// message go, and purges.
    async fn sweep(&mut self) {
        self.end_unlinked().await;
        for daemon_id in self.end_expired().await {
            self.dispatch(&daemon_id).await;
        }
        if let Err(error) = blocking(&self.db, sweep::purge).await {
            tracing::warn!(%error, "mail outbox not purged");
        }
    }

    /// Ends the rows whose time is up and names their daemons.
    async fn end_expired(&mut self) -> HashSet<String> {
        let inbox = Arc::clone(&self.inbox);
        let in_flight = self.lanes.in_flight();
        let end = move |db: &Database| {
            let rows = db.expired_outbox_messages(now_ms())?;
            let end = OutboxEnd::Expired;
            Ok(sweep::end_rows(db, &*inbox, rows, end, &in_flight))
        };
        match blocking(&self.db, end).await {
            Ok(ended) => self.forget(ended),
            Err(e) => {
                self.read_failed(&e);
                HashSet::new()
            }
        }
    }

    /// Ends the queued rows of the suspects that are not linked any more. A
    /// suspect with rows left is looked at again.
    async fn end_unlinked(&mut self) {
        for daemon_id in self.suspects.clone() {
            let transport = Arc::clone(&self.transport);
            let inbox = Arc::clone(&self.inbox);
            let in_flight = self.lanes.in_flight();
            let daemon = daemon_id.clone();
            let end = move |db: &Database| {
                if transport.is_linked(&daemon)? {
                    return Ok(Ended::default());
                }
                let rows = db.queued_outbox_messages_for(&daemon)?;
                let end = OutboxEnd::Failed {
                    code: notice::UNLINKED,
                };
                Ok(sweep::end_rows(db, &*inbox, rows, end, &in_flight))
            };
            match blocking(&self.db, end).await {
                Ok(ended) => {
                    if !ended.left {
                        self.suspects.remove(&daemon_id);
                    }
                    self.forget(ended);
                }
                Err(error) => {
                    tracing::warn!(daemon = %daemon_id, %error, "unlinked mail not ended");
                }
            }
        }
    }

    /// Resets the lanes that lost a message and names their daemons.
    fn forget(&mut self, ended: Ended) -> HashSet<String> {
        ended
            .lanes
            .into_iter()
            .map(|key| {
                self.lanes.reset(&key);
                key.daemon_id
            })
            .collect()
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

    /// Ends what is expired, then starts what may go: on this daemon, and on
    /// any other that lost a message.
    async fn drain(&mut self, daemon_id: &str) {
        let mut daemons = self.end_expired().await;
        daemons.insert(daemon_id.to_owned());
        for daemon_id in daemons {
            self.dispatch(&daemon_id).await;
        }
    }

    /// Starts the head of every lane of the daemon that may go now.
    async fn dispatch(&mut self, daemon_id: &str) {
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
            // An expired head that could not be ended holds its lane.
            if let Some(row) = self.head(&key).await
                && row.message.expires_ms > now_ms()
            {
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
        let transport = Arc::clone(&self.transport);
        let caps = self.timings.caps;
        // The `Answer` is made with the row, so none exists without it.
        let insert = move |db: &Database| {
            let refused = match transport.is_linked(&message.to_daemon_id) {
                Ok(false) => SendError::NotLinked,
                Err(e) => SendError::Db(e),
                Ok(true) => {
                    match db.insert_outbox_message_capped(&message, &caps, now_ms(), EXPIRY_MS) {
                        Ok(OutboxInsert::Queued) => {
                            return Ok(Ok(Answer {
                                reply: Some(reply),
                                message_id: id,
                            }));
                        }
                        Ok(OutboxInsert::RateLimited(n)) => SendError::RateLimited(n),
                        Ok(OutboxInsert::DaemonQueueFull(n)) => SendError::DaemonQueueFull(n),
                        Ok(OutboxInsert::RoomQueueFull(n)) => SendError::RoomQueueFull(n),
                        Err(e) => SendError::Db(e),
                    }
                }
            };
            Ok(Err((reply, refused)))
        };
        let answer = match blocking(&self.db, insert).await {
            Ok(Ok(answer)) => answer,
            Ok(Err((reply, refused))) => {
                let _ = reply.send(Err(refused));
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
        // Asked before the answer: a link that comes up after it has its own
        // signal.
        let live = self.transport.is_live(&key.daemon_id);
        answer.queued();
        // Something older may be free to go.
        if live {
            self.drain(&key.daemon_id).await;
        }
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
            started: self.lanes.start(&key, &row.message.id),
            key,
            moved: false,
        };
        let db = Arc::clone(&self.db);
        let transport = Arc::clone(&self.transport);
        let inbox = answer.is_none().then(|| Arc::clone(&self.inbox));
        let stop = self.stop.clone();
        let message_id = row.message.id.clone();
        self.runtime.spawn(async move {
            let recorded = attempt(&db, &transport, inbox, row, timeout, stop).await;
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
