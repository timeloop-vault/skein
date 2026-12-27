//! The scripted transport and the database under the router.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use skein_proto::peer::{PeerMailDelivered, PeerRequest};
use tempfile::TempDir;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::db::test_support::fresh_db;
use crate::db::{Database, MailOutboxRow, OutboxCaps, SendRate};
use crate::peer_mail::{
    Attempt, MailRouter, Mailbox, NewSend, PeerMailTransport, SendOutcome, SenderInbox, Timings,
};

/// One call of the transport.
#[derive(Debug, Clone)]
pub struct Seen {
    pub daemon: String,
    pub id: String,
    pub to: String,
    pub body: String,
    pub sent_ms: i64,
    pub at: Instant,
}

/// What the transport does with a call.
pub enum Act {
    Deliver,
    Reply(Attempt),
    After(Duration, Box<Act>),
    /// Delivers once [`Wire::release`] lets it.
    Hold,
    /// Never answers.
    Hang,
    /// Takes the attempt's task down.
    Panic,
}

type Script = Box<dyn Fn(&Seen, usize) -> Act + Send>;

#[derive(Default)]
struct State {
    live: HashSet<String>,
    unlinked: HashSet<String>,
    lookup_broken: bool,
    /// Calls of `is_linked`.
    lookups: usize,
    seen: Vec<Seen>,
    /// Ids answered `Delivered`, in the order of the answers.
    delivered: Vec<String>,
    script: Option<Script>,
    open: HashMap<String, usize>,
    max_lane: usize,
    max_daemon: usize,
}

pub struct Wire {
    state: Arc<Mutex<State>>,
    gate: Arc<Semaphore>,
}

/// Counts a call as open until its future is gone.
struct Open(Arc<Mutex<State>>, [String; 2]);

impl Drop for Open {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        for key in &self.1 {
            *state.open.get_mut(key).unwrap() -= 1;
        }
    }
}

impl Wire {
    pub fn set_live(&self, daemon: &str, live: bool) {
        let mut state = self.state.lock();
        if live {
            state.live.insert(daemon.to_owned());
        } else {
            state.live.remove(daemon);
        }
    }

    /// Every daemon is linked until this says otherwise.
    pub fn set_linked(&self, daemon: &str, linked: bool) {
        let mut state = self.state.lock();
        if linked {
            state.unlinked.remove(daemon);
        } else {
            state.unlinked.insert(daemon.to_owned());
        }
    }

    /// `is_linked` fails while set.
    pub fn break_lookup(&self, broken: bool) {
        self.state.lock().lookup_broken = broken;
    }

    pub fn lookups(&self) -> usize {
        self.state.lock().lookups
    }

    /// The `usize` is how many calls came before.
    pub fn script(&self, script: impl Fn(&Seen, usize) -> Act + Send + 'static) {
        self.state.lock().script = Some(Box::new(script));
    }

    pub fn release(&self, calls: usize) {
        self.gate.add_permits(calls);
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.state.lock().seen.clone()
    }

    pub fn delivered_ids(&self) -> Vec<String> {
        self.state.lock().delivered.clone()
    }

    pub fn max_per_lane(&self) -> usize {
        self.state.lock().max_lane
    }

    pub fn max_per_daemon(&self) -> usize {
        self.state.lock().max_daemon
    }
}

pub fn delivered(to: &str) -> PeerMailDelivered {
    PeerMailDelivered {
        room_id: to.to_owned(),
        room_name: None,
        harness_id: "h1".to_owned(),
        harness_name: None,
    }
}

impl PeerMailTransport for Wire {
    fn is_live(&self, daemon_id: &str) -> bool {
        self.state.lock().live.contains(daemon_id)
    }

    fn is_linked(&self, daemon_id: &str) -> Result<bool, String> {
        let mut state = self.state.lock();
        state.lookups += 1;
        if state.lookup_broken {
            return Err("links not read".to_owned());
        }
        Ok(!state.unlinked.contains(daemon_id))
    }

    fn deliver(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        _timeout: Duration,
    ) -> BoxFuture<'static, Attempt> {
        let PeerRequest::MailDeliver {
            message_id,
            to,
            body,
            sent_ms,
            ..
        } = request
        else {
            panic!("only mail is sent");
        };
        let seen = Seen {
            daemon: daemon_id.to_owned(),
            id: message_id,
            to,
            body,
            sent_ms,
            at: Instant::now(),
        };
        let lane = format!("{daemon_id}/{}", seen.to);
        let mut state = self.state.lock();
        let mut act = match &state.script {
            Some(script) => script(&seen, state.seen.len()),
            None => Act::Deliver,
        };
        state.seen.push(seen.clone());
        let n = state.open.entry(lane.clone()).or_default();
        *n += 1;
        let n = *n;
        state.max_lane = state.max_lane.max(n);
        let n = state.open.entry(daemon_id.to_owned()).or_default();
        *n += 1;
        let n = *n;
        state.max_daemon = state.max_daemon.max(n);
        drop(state);
        let open = Open(Arc::clone(&self.state), [lane, daemon_id.to_owned()]);
        let gate = Arc::clone(&self.gate);
        Box::pin(async move {
            let attempt = loop {
                match act {
                    Act::Deliver => {
                        open.0.lock().delivered.push(seen.id.clone());
                        break Attempt::Delivered(delivered(&seen.to));
                    }
                    Act::Reply(attempt) => break attempt,
                    Act::After(wait, then) => {
                        tokio::time::sleep(wait).await;
                        act = *then;
                    }
                    Act::Hold => {
                        gate.acquire().await.unwrap().forget();
                        act = Act::Deliver;
                    }
                    Act::Hang => std::future::pending().await,
                    Act::Panic => panic!("the scripted transport panics"),
                }
            };
            drop(open);
            attempt
        })
    }
}

/// The sending harness is told, else the room's `lead`.
#[derive(Default)]
pub struct Inbox {
    /// Lookups fail while set.
    pub broken: AtomicBool,
    pub recipient_calls: AtomicUsize,
    changed: Mutex<Vec<Mailbox>>,
}

impl Inbox {
    pub fn changed_log(&self) -> Vec<Mailbox> {
        self.changed.lock().clone()
    }
}

impl SenderInbox for Inbox {
    fn recipient(
        &self,
        from_room_id: &str,
        from_harness_id: Option<&str>,
    ) -> Result<Option<Mailbox>, String> {
        self.recipient_calls.fetch_add(1, Ordering::SeqCst);
        if self.broken.load(Ordering::SeqCst) {
            return Err("no rooms".to_owned());
        }
        Ok(Some(Mailbox {
            room_id: from_room_id.to_owned(),
            harness_id: from_harness_id.unwrap_or("lead").to_owned(),
        }))
    }

    fn changed(&self, mailbox: &Mailbox) {
        self.changed.lock().push(mailbox.clone());
    }
}

/// Caps no test reaches.
pub fn roomy() -> OutboxCaps {
    OutboxCaps {
        rate: SendRate {
            limit: 10_000,
            window_ms: 60_000,
        },
        queued_per_daemon: 10_000,
        queued_per_room: 10_000,
    }
}

pub struct Rig {
    dir: TempDir,
    pub db: Arc<Database>,
    pub wire: Arc<Wire>,
    pub inbox: Arc<Inbox>,
}

impl Rig {
    pub fn new() -> Self {
        let (dir, db) = fresh_db();
        Self {
            dir,
            db: Arc::new(db),
            wire: Arc::new(Wire {
                state: Arc::default(),
                gate: Arc::new(Semaphore::new(0)),
            }),
            inbox: Arc::default(),
        }
    }

    pub fn live(daemon: &str) -> Self {
        let rig = Self::new();
        rig.wire.set_live(daemon, true);
        rig
    }

    pub fn router(&self) -> MailRouter {
        self.router_with(Timings::default())
    }

    pub fn router_with(&self, timings: Timings) -> MailRouter {
        MailRouter::new(
            Arc::clone(&self.db),
            self.wire.clone(),
            self.inbox.clone(),
            Handle::current(),
            timings,
        )
    }

    /// Runs `sql` over a second connection, to break the database under the
    /// router and mend it.
    pub fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.dir.path().join("test.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    /// Moves a message's expiry into the past.
    pub fn expire(&self, id: &str) {
        self.sql(&format!(
            "UPDATE mail_outbox SET expires_ms = 1 WHERE id = '{id}'"
        ));
    }

    /// The bodies of the notices in one mailbox of room `s0`.
    pub fn notices(&self, harness: &str) -> Vec<String> {
        self.db
            .all_harness_messages("s0", harness)
            .unwrap()
            .into_iter()
            .filter(|m| m.notice.is_some())
            .map(|m| m.body)
            .collect()
    }

    pub fn row(&self, id: &str) -> MailOutboxRow {
        self.db.outbox_message(id).unwrap().unwrap()
    }

    /// Sends a message that must come back `Queued`.
    pub async fn queue(&self, router: &MailRouter, daemon: &str, to: &str, body: &str) -> String {
        match router.send(message(daemon, to, body)).await.unwrap() {
            SendOutcome::Queued { message_id } => message_id,
            other => panic!("{other:?}"),
        }
    }
}

pub fn message(daemon: &str, to: &str, body: &str) -> NewSend {
    NewSend {
        to_daemon_id: daemon.to_owned(),
        to_id: to.to_owned(),
        from_room_id: "s0".to_owned(),
        body: body.to_owned(),
        ..NewSend::default()
    }
}

/// Lets everything that can run without a timer run (the clock is paused and
/// does not move while the blocking pool works).
pub async fn settle() {
    tokio::time::sleep(Duration::from_millis(10)).await;
}
