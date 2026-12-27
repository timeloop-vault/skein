//! The scripted transport and the database under the router.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use skein_proto::peer::{PeerMailDelivered, PeerRequest};
use tempfile::TempDir;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::db::test_support::fresh_db;
use crate::db::{Database, MailOutboxRow};
use crate::peer_mail::{Attempt, MailRouter, NewSend, PeerMailTransport, SendOutcome, Timings};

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

pub struct Rig {
    dir: TempDir,
    pub db: Arc<Database>,
    pub wire: Arc<Wire>,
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
