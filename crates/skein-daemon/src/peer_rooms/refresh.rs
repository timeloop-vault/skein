//! Keeps the last room list of each linked daemon, by asking for it itself:
//! when a link comes up and then periodically. The only writer of the cache.
//! An agent's call that is told `listing_disabled` only says so here.
//!
//! One task owns every write, and fetches report back to it, so a link check
//! and the store that follows it cannot interleave with an unlink's delete.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use skein_proto::peer::{PeerRequest, PeerRoomList};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::task::{Id, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};

use super::clean;
use crate::db::{CachedRooms, Database};
use crate::peer_link::PeerRoute;
use crate::peer_mail::PeerDirectory;
use crate::review::now_ms;

#[cfg(test)]
mod tests;

/// The refresher's waits; tests shrink them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timings {
    /// Between the fetches of every live peer.
    pub interval: Duration,
    /// The deadline of one fetch.
    pub timeout: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(60),
            timeout: Duration::from_secs(10),
        }
    }
}

enum Event {
    Start,
    Live(String),
    Unlinked,
    Disabled(String),
}

/// What one fetch came to.
enum Fetched {
    Rooms(CachedRooms),
    /// The peer does not list its rooms: what it said before is dropped.
    Disabled,
    /// Anything else: the cache stays.
    Failed,
}

/// The handle of the refresh task. Dropping it ends the task.
pub(crate) struct Refresher {
    events: mpsc::UnboundedSender<Event>,
    stop: watch::Sender<bool>,
}

impl Refresher {
    /// Fetches what it is told of at once; the periodic fetches wait for
    /// [`Self::start`].
    pub(crate) fn new(
        db: Arc<Database>,
        route: PeerRoute,
        directory: PeerDirectory,
        runtime: &Handle,
        timings: Timings,
    ) -> Self {
        let (events, received) = mpsc::unbounded_channel();
        let (stop, stopped) = watch::channel(false);
        let task = Task {
            db,
            route,
            directory,
            timings,
            fetches: JoinSet::new(),
            running: HashMap::new(),
        };
        runtime.spawn(task.run(received, stopped));
        Self { events, stop }
    }

    /// Drops the caches of daemons no longer linked, fetches the live ones and
    /// begins the periodic fetches.
    pub(crate) fn start(&self) {
        let _ = self.events.send(Event::Start);
    }

    /// The link to `daemon_id` became live. Never blocks.
    pub(crate) fn wake_live(&self, daemon_id: &str) {
        let _ = self.events.send(Event::Live(daemon_id.to_owned()));
    }

    /// A link or credential is gone. Never blocks.
    pub(crate) fn wake_unlinked(&self) {
        let _ = self.events.send(Event::Unlinked);
    }

    /// `daemon_id` answered an agent's call `listing_disabled`: its cache is
    /// deleted without asking it again, which could fail and keep it. Never
    /// blocks.
    pub(crate) fn wake_disabled(&self, daemon_id: &str) {
        let _ = self.events.send(Event::Disabled(daemon_id.to_owned()));
    }

    /// For good: nothing is fetched or written any more, but for a write
    /// already under way.
    pub(crate) fn stop(&self) {
        self.stop.send_replace(true);
    }
}

struct Task {
    db: Arc<Database>,
    route: PeerRoute,
    directory: PeerDirectory,
    timings: Timings,
    fetches: JoinSet<Fetched>,
    running: HashMap<Id, InFlight>,
}

/// One fetch in flight.
struct InFlight {
    peer: String,
    /// Fetch again after it: the link came up again, so it may be on the old
    /// connection.
    again: bool,
    /// Its reply is older than a `listing_disabled` and is not applied.
    discard: bool,
}

impl Task {
    async fn run(
        mut self,
        mut events: mpsc::UnboundedReceiver<Event>,
        mut stopped: watch::Receiver<bool>,
    ) {
        let mut ticks = tokio::time::interval(self.timings.interval);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut started = false;
        loop {
            tokio::select! {
                biased;
                // In a block: the guard it returns is not `Send`.
                () = async { let _ = stopped.wait_for(|stop| *stop).await; } => return,
                event = events.recv() => match event {
                    None => return,
                    Some(Event::Start) => {
                        started = true;
                        ticks.reset_at(Instant::now());
                    }
                    Some(Event::Live(daemon_id)) => self.fetch(daemon_id),
                    Some(Event::Unlinked) => self.prune().await,
                    Some(Event::Disabled(daemon_id)) => self.disabled(daemon_id).await,
                },
                Some(done) = self.fetches.join_next_with_id() => self.finished(done).await,
                _ = ticks.tick(), if started => self.tick().await,
            }
        }
    }

    async fn tick(&mut self) {
        self.prune().await;
        let directory = self.directory.clone();
        let linked = blocking(move || directory.linked()).await;
        for (daemon_id, _) in linked.unwrap_or_default() {
            if self.route.is_live(&daemon_id) {
                self.fetch(daemon_id);
            }
        }
    }

    fn fetch(&mut self, daemon_id: String) {
        if let Some(flight) = self.running.values_mut().find(|f| f.peer == daemon_id) {
            flight.again = true;
            return;
        }
        let route = self.route.clone();
        let timeout = self.timings.timeout;
        let peer = daemon_id.clone();
        let handle = self
            .fetches
            .spawn(async move { ask(&route, &peer, timeout).await });
        let flight = InFlight {
            peer: daemon_id,
            again: false,
            discard: false,
        };
        self.running.insert(handle.id(), flight);
    }

    async fn disabled(&mut self, daemon_id: String) {
        if let Some(flight) = self.running.values_mut().find(|f| f.peer == daemon_id) {
            flight.discard = true;
        }
        self.apply(daemon_id, Fetched::Disabled).await;
    }

    async fn finished(&mut self, done: Result<(Id, Fetched), tokio::task::JoinError>) {
        let (task, fetched) = match done {
            Ok((task, fetched)) => (task, fetched),
            Err(e) => (e.id(), Fetched::Failed),
        };
        let Some(flight) = self.running.remove(&task) else {
            return;
        };
        if !flight.discard {
            self.apply(flight.peer.clone(), fetched).await;
        }
        if flight.again {
            self.fetch(flight.peer);
        }
    }

    async fn apply(&self, daemon_id: String, fetched: Fetched) {
        let db = Arc::clone(&self.db);
        let directory = self.directory.clone();
        let _ = blocking(move || match fetched {
            Fetched::Failed => Ok(()),
            Fetched::Disabled => db.delete_peer_rooms(&daemon_id),
            // Unknown whether linked: nothing new is stored, nothing dropped.
            Fetched::Rooms(cache) => {
                if directory.is_linked(&daemon_id)? {
                    db.store_peer_rooms(&daemon_id, &cache)
                } else {
                    Ok(())
                }
            }
        })
        .await;
    }

    /// Deletes the caches of daemons linked in neither direction. One that
    /// cannot be told is kept.
    async fn prune(&self) {
        let db = Arc::clone(&self.db);
        let directory = self.directory.clone();
        let _ = blocking(move || {
            for daemon_id in db.cached_peer_ids()? {
                if directory.is_linked(&daemon_id) == Ok(false) {
                    db.delete_peer_rooms(&daemon_id)?;
                }
            }
            Ok(())
        })
        .await;
    }
}

async fn ask(route: &PeerRoute, daemon_id: &str, timeout: Duration) -> Fetched {
    match route
        .request(daemon_id, PeerRequest::ListRooms {}, timeout)
        .await
    {
        Ok(Ok(reply)) => match clean::decode::<PeerRoomList>(reply) {
            Some(list) => {
                let list = clean::room_list(list);
                Fetched::Rooms(CachedRooms {
                    rooms: list.rooms.into_iter().map(Into::into).collect(),
                    has_more: list.has_more,
                    unreadable_rooms: list.unreadable_rooms,
                    as_of_ms: now_ms(),
                })
            }
            None => Fetched::Failed,
        },
        Ok(Err(code)) if code == "listing_disabled" => Fetched::Disabled,
        Ok(Err(_)) | Err(_) => Fetched::Failed,
    }
}

/// Runs `work` off the async workers; a failure is logged.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Option<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Some(value),
        Ok(Err(error)) => {
            tracing::warn!(%error, "peer rooms: refresh failed");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "peer rooms: refresh failed");
            None
        }
    }
}
