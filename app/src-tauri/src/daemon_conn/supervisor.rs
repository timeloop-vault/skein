//! Connecting to skeind, adopting the connection, and reconnecting.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use skein_client::{Client, ConnectError};
use skein_proto::wire::Endpoint;
use tokio::sync::mpsc;

use super::reconnect::watch_connections;
use super::state::MismatchKind;
use super::swap_link::SwapLink;
use super::{ChildWatch, DaemonKind, DaemonState, DaemonStateEvent, Seams, Timings};
use crate::socket_calls::app_hello;
use crate::socket_events::subscribe_into;
use crate::socket_link::SocketLink;
use crate::socket_link::page_streams::PageStreams;

pub(super) struct Inner {
    pub(super) kind: DaemonKind,
    /// The persistent id of the daemon last adopted (a remote's is known
    /// from the start: it is the configured one).
    daemon_id: Mutex<Option<String>>,
    pub(super) endpoint: Endpoint,
    /// The build string a daemon must report, exactly.
    pub(super) app_build: String,
    pub(super) runtime: tokio::runtime::Handle,
    pub(super) seams: Seams,
    pub(super) timings: Timings,
    /// Set when the app could not build its connection at all; see
    /// [`Supervisor::unavailable`].
    unavailable: Option<String>,
    pub(super) link: Arc<SwapLink>,
    state: Mutex<DaemonState>,
    pub(super) generation: AtomicU64,
    /// Bumped by every explicit connect (`Start`, `Restart`), so a reconnect
    /// loop that slept through one knows it is no longer wanted.
    pub(super) epoch: AtomicU64,
    /// The connection the link wraps, kept to wait on its end.
    pub(super) client: Mutex<Option<Client>>,
    /// One connect cycle at a time.
    connecting: tokio::sync::Mutex<()>,
    /// Held for the whole of a `restart`: a second one returns at once.
    pub(super) restarting: tokio::sync::Mutex<()>,
    /// Hands each connection's end to the watcher task. A channel rather than
    /// a spawn from `adopt`, which would make `adopt` and the reconnect loop
    /// recursive futures whose `Send`-ness the compiler cannot prove.
    pub(super) watch: mpsc::UnboundedSender<(u64, Closed)>,
    /// The last `daemon-stopping` seen: the generation it came on and why.
    pub(super) announced: Mutex<Option<(u64, String)>>,
    /// The page's stream forwarders (#902). One for the app's life, shared by
    /// every supervisor and handed to every connection's link, since the page
    /// outlives a reconnect.
    page_streams: Arc<PageStreams>,
}

pub(super) type Closed = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Who is connecting, which decides the states it may start from.
#[derive(Clone, Copy)]
pub(super) enum Entry {
    /// An explicit start (boot, Retry, Start daemon).
    Start,
    /// The tail of a `restart`, which has set `reconnecting` itself.
    Restart,
    /// The reconnect loop begun at this epoch.
    Reconnect(u64),
}

/// The managed state: cheap to clone.
#[derive(Clone)]
pub(crate) struct Supervisor(pub(super) Arc<Inner>);

/// What a supervisor is built from, besides the runtime, seams and registry.
pub(crate) struct Config {
    pub kind: DaemonKind,
    pub endpoint: Endpoint,
    /// The build string a local daemon must report, exactly.
    pub app_build: String,
    pub timings: Timings,
}

/// What a remote supervisor says when nothing answers at its endpoint: it
/// never starts the daemon, so it only waits for it.
fn remote_not_running(daemon_id: &str) -> String {
    format!("the remote Skein daemon {daemon_id} is not reachable")
}

/// Maps a failed connect to the state it leaves the app in.
pub(super) fn classify(error: &ConnectError) -> DaemonState {
    match error {
        ConnectError::VersionMismatch { client, daemon, .. } => DaemonState::Mismatch {
            kind: MismatchKind::Protocol,
            daemon: daemon.to_string(),
            app: client.to_string(),
        },
        other => DaemonState::Failed {
            message: other.to_string(),
        },
    }
}

impl Supervisor {
    /// Returns the supervisor and its link. Connects nothing yet.
    /// `page_streams` is the app's one registry, the same for every daemon.
    pub(crate) fn new(
        config: Config,
        runtime: tokio::runtime::Handle,
        seams: Seams,
        page_streams: Arc<PageStreams>,
    ) -> (Self, Arc<SwapLink>) {
        Self::build(config, runtime, seams, page_streams, None)
    }

    /// A supervisor that can never connect: the app could not even work out
    /// what to connect to (`message` says why). Every connect attempt ends in
    /// `Failed { message }`, so the webview shows the reason, and the link
    /// answers "not connected". Same code path as a normal supervisor, so the
    /// state is emitted and stored the usual way.
    pub(crate) fn unavailable(
        message: String,
        runtime: tokio::runtime::Handle,
        seams: Seams,
        page_streams: Arc<PageStreams>,
    ) -> (Self, Arc<SwapLink>) {
        // The endpoint is never dialled; any value will do.
        let config = Config {
            kind: DaemonKind::Local,
            endpoint: Endpoint::for_profile("unavailable", std::path::Path::new("")),
            app_build: String::new(),
            timings: Timings::default(),
        };
        Self::build(config, runtime, seams, page_streams, Some(message))
    }

    fn build(
        config: Config,
        runtime: tokio::runtime::Handle,
        seams: Seams,
        page_streams: Arc<PageStreams>,
        unavailable: Option<String>,
    ) -> (Self, Arc<SwapLink>) {
        let link = Arc::new(SwapLink::default());
        let (watch, watching) = mpsc::unbounded_channel();
        let known_id = match &config.kind {
            DaemonKind::Local => None,
            DaemonKind::Remote { daemon_id } => Some(daemon_id.clone()),
        };
        let inner = Inner {
            kind: config.kind,
            daemon_id: Mutex::new(known_id),
            endpoint: config.endpoint,
            app_build: config.app_build,
            runtime,
            seams,
            timings: config.timings,
            unavailable,
            link: Arc::clone(&link),
            state: Mutex::new(DaemonState::Connecting),
            generation: AtomicU64::new(0),
            epoch: AtomicU64::new(0),
            client: Mutex::new(None),
            connecting: tokio::sync::Mutex::new(()),
            restarting: tokio::sync::Mutex::new(()),
            watch,
            announced: Mutex::new(None),
            page_streams,
        };
        let inner = Arc::new(inner);
        inner
            .runtime
            .spawn(watch_connections(Arc::downgrade(&inner), watching));
        (Self(inner), link)
    }

    /// This daemon's link slot; it answers "not connected" while the daemon
    /// is down.
    pub(crate) fn link(&self) -> Arc<SwapLink> {
        Arc::clone(&self.0.link)
    }

    /// The daemon's persistent id: a remote's configured one, a local one's
    /// from the last hello it answered (`None` before the first).
    pub(crate) fn daemon_id(&self) -> Option<String> {
        self.0.daemon_id.lock().clone()
    }

    /// Refuses what only the local daemon allows: starting, stopping or
    /// replacing it.
    ///
    /// # Errors
    /// This is a remote daemon.
    pub(crate) fn require_local(&self) -> Result<(), String> {
        if self.0.kind.is_local() {
            Ok(())
        } else {
            Err("only the local daemon can be started or stopped from this app".to_owned())
        }
    }

    pub(crate) fn state(&self) -> DaemonState {
        self.0.state.lock().clone()
    }

    /// `state` with the daemon it belongs to, as the webview gets it.
    pub(crate) fn state_event(&self) -> DaemonStateEvent {
        self.event_for(self.state())
    }

    /// `state` (one this supervisor returned) with its daemon.
    pub(crate) fn event_for(&self, state: DaemonState) -> DaemonStateEvent {
        DaemonStateEvent {
            daemon_id: self.daemon_id(),
            is_local: self.0.kind.is_local(),
            state,
        }
    }

    /// Stores and emits, in one hold of the lock so the order is kept.
    pub(super) fn set_state(&self, state: &DaemonState) {
        let mut slot = self.0.state.lock();
        slot.clone_from(state);
        (self.0.seams.emit)(&self.event_for(state.clone()));
    }

    /// Stores and emits `state` only when `when` holds for the current one,
    /// in one hold of the lock.
    pub(super) fn set_state_if(
        &self,
        when: impl FnOnce(&DaemonState) -> bool,
        state: &DaemonState,
    ) -> bool {
        let mut slot = self.0.state.lock();
        if !when(&slot) {
            return false;
        }
        slot.clone_from(state);
        (self.0.seams.emit)(&self.event_for(state.clone()));
        true
    }

    /// Connects, starting skeind first when none runs. Returns the state it
    /// ended in: `Connected`, `Mismatch` or `Failed`.
    pub(crate) async fn connect_or_start(&self) -> DaemonState {
        self.attempt(Entry::Start).await
    }

    /// Whether `entry` may leave `state`: `Connected` is never dialled over,
    /// `Stopped` only by an explicit start, and a reconnect loop only while
    /// no explicit connect has happened since it began.
    fn may_attempt(&self, entry: Entry, state: &DaemonState) -> bool {
        match entry {
            Entry::Start => matches!(
                state,
                DaemonState::Connecting
                    | DaemonState::Stopped { .. }
                    | DaemonState::Failed { .. }
                    | DaemonState::Mismatch { .. }
            ),
            Entry::Restart => matches!(state, DaemonState::Reconnecting),
            Entry::Reconnect(epoch) => {
                matches!(
                    state,
                    DaemonState::Reconnecting | DaemonState::Failed { .. }
                ) && epoch == self.0.epoch.load(Ordering::SeqCst)
            }
        }
    }

    /// The one connect path: one attempt at a time, and the state is checked
    /// again once the lock is held, so a caller that waited behind another
    /// attempt gets its result instead of dialling a second connection.
    pub(super) async fn attempt(&self, entry: Entry) -> DaemonState {
        let _cycle = self.0.connecting.lock().await;
        if let Some(message) = &self.0.unavailable {
            let state = DaemonState::Failed {
                message: message.clone(),
            };
            self.set_state(&state);
            return state;
        }
        let current = self.state();
        if !self.may_attempt(entry, &current) {
            return current;
        }
        match entry {
            Entry::Start => {
                self.0.epoch.fetch_add(1, Ordering::SeqCst);
                self.set_state(&DaemonState::Connecting);
            }
            Entry::Restart => {
                self.0.epoch.fetch_add(1, Ordering::SeqCst);
            }
            Entry::Reconnect(_) => {
                if current != DaemonState::Reconnecting {
                    self.set_state(&DaemonState::Reconnecting);
                }
            }
        }
        let (state, closed) = match self.dial().await {
            Ok(client) => match self.adopt(client).await {
                Ok((state, closed)) => (state, Some(closed)),
                Err(state) => (state, None),
            },
            Err(state) => (state, None),
        };
        self.set_state(&state);
        // Only now, with `connected` stored: a close that already happened is
        // seen by the watcher as the current generation's.
        if let (Some(closed), DaemonState::Connected { generation, .. }) = (closed, &state) {
            // The watcher is gone only when the supervisor is dropped.
            let _ = self.0.watch.send((*generation, closed));
        }
        state
    }

    /// One connection, or the state that explains why not.
    async fn dial(&self) -> Result<Client, DaemonState> {
        let endpoint = &self.0.endpoint;
        match Client::connect(endpoint, app_hello()).await {
            Ok(client) => return Ok(client),
            Err(ConnectError::NotRunning) => {}
            Err(e) => return Err(classify(&e)),
        }
        // Only the local daemon is the app's to start.
        if let DaemonKind::Remote { daemon_id } = &self.0.kind {
            return Err(DaemonState::Failed {
                message: remote_not_running(daemon_id),
            });
        }
        let watch = self
            .0
            .seams
            .launcher
            .start_daemon()
            .map_err(|message| DaemonState::Failed { message })?;
        let timings = &self.0.timings;
        let deadline = tokio::time::Instant::now() + timings.start_timeout;
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(timings.poll_every).await;
            match Client::connect(endpoint, app_hello()).await {
                Ok(client) => return Ok(client),
                Err(ConnectError::NotRunning) => {}
                Err(e) => return Err(classify(&e)),
            }
        }
        Err(DaemonState::Failed {
            message: start_failure(&watch, timings.start_timeout.as_secs()),
        })
    }

    /// Checks the daemon's build, subscribes, serves its calls, installs the
    /// link and starts the tray. The `Err` is the state to report; the link
    /// is installed only on `Ok`, with the future that ends with the connection.
    async fn adopt(&self, client: Client) -> Result<(DaemonState, Closed), DaemonState> {
        let inner = &self.0;
        match &inner.kind {
            // The protocol matched or the hello would have been refused; a
            // remote daemon's build is its own business (D4).
            DaemonKind::Remote { daemon_id } if client.daemon_id() != daemon_id => {
                return Err(DaemonState::Failed {
                    message: format!(
                        "the daemon answered as {}, but this one is configured as {daemon_id}",
                        client.daemon_id()
                    ),
                });
            }
            DaemonKind::Local if client.build() != inner.app_build => {
                return Err(DaemonState::Mismatch {
                    kind: MismatchKind::Build,
                    daemon: client.build().to_owned(),
                    app: inner.app_build.clone(),
                });
            }
            DaemonKind::Remote { .. } | DaemonKind::Local => {}
        }
        let daemon_id = client.daemon_id().to_owned();
        let instance_id = client.instance_id().to_owned();
        // `since` ahead of the daemon is answered with a gap at its current
        // seq: live from now, no history replayed. The webview reads its
        // snapshots after `connected` and drops older events by seq.
        // Connects are serialized, so this is the generation the connection
        // gets below.
        let generation = inner.generation.load(Ordering::SeqCst) + 1;
        subscribe_into(
            &client,
            &instance_id,
            u64::MAX,
            self.tee_for(generation, &daemon_id),
            &inner.runtime,
        )
        .await
        .map_err(|e| DaemonState::Failed {
            message: format!("cannot subscribe to the daemon's events: {e}"),
        })?;
        if let Some(receiver) = client.take_calls() {
            (inner.seams.serve_calls)(daemon_id.clone(), receiver);
        }
        // Before the link is installed: a late close of the previous
        // connection compares against this to know it was superseded.
        inner.generation.store(generation, Ordering::SeqCst);
        // Before `connected` is stored, so that event already names it.
        *inner.daemon_id.lock() = Some(daemon_id);
        inner.link.set(Some(Arc::new(SocketLink::new(
            client.clone(),
            inner.runtime.clone(),
            Arc::clone(&inner.page_streams),
        ))));
        let closed = client.closed();
        let build = client.build().to_owned();
        *inner.client.lock() = Some(client);
        if inner.kind.is_local()
            && let Err(e) = inner.seams.launcher.start_tray()
        {
            tracing::warn!(error = %e, "the tray helper did not start");
        }
        let state = DaemonState::Connected {
            instance_id,
            build,
            generation,
        };
        Ok((state, Box::pin(closed)))
    }
}

/// Why a started skeind never accepted a connection (#895): how it ended and
/// the end of its stderr when it exited, else the timeout and "still running".
fn start_failure(watch: &ChildWatch, timeout_secs: u64) -> String {
    if watch.has_exited() {
        format!("skeind did not start: {}", watch.describe())
    } else {
        format!(
            "skeind did not start within {timeout_secs} s ({})",
            watch.describe()
        )
    }
}
