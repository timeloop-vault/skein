//! Connecting to skeind, adopting the connection, and reconnecting.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use skein_client::{Client, ConnectError};
use skein_proto::wire::{Endpoint, Hello};
use tokio::sync::mpsc;

use super::reconnect::watch_connections;
use super::remote::{
    IdentifiedHook, LocalIdSource, classify_remote, local_collision, refuse_calls, remote_hello,
    wrong_daemon,
};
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
    pub(super) state: Mutex<DaemonState>,
    /// Set once by `shut_down` (a remote host removed), under the state lock:
    /// from then on nothing is stored, emitted, connected or adopted.
    pub(super) removed: AtomicBool,
    /// The wait a rate-limited host asked for, read by the retry loop.
    pub(super) retry_floor: Mutex<Option<Duration>>,
    /// Tests: an error to fail connect attempts with, or `None` to let the
    /// real connect run.
    #[cfg(test)]
    pub(super) fault: Mutex<Option<Fault>>,
    /// Tests: the hello to send instead of the kind's own.
    #[cfg(test)]
    pub(super) hello_override: Mutex<Option<skein_proto::wire::Hello>>,
    /// A remote's way to read the local daemon's id (set by the daemon set),
    /// so an address that turns out to be this computer's own daemon is refused.
    pub(super) local_id: Mutex<Option<LocalIdSource>>,
    /// Local only: told the daemon's id each time a connection is adopted.
    pub(super) identified: Mutex<Option<IdentifiedHook>>,
    /// Set (under the state lock) once this remote was found to be the local
    /// daemon: no `connected` is stored from then on.
    pub(super) collided: AtomicBool,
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

/// Tests: called before every connect; an error fails that attempt.
#[cfg(test)]
pub(super) type Fault = Arc<dyn Fn() -> Option<ConnectError> + Send + Sync>;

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

/// Maps a failed connect to the local daemon's state. (A remote daemon's is
/// `remote::classify_remote`.)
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
            removed: AtomicBool::new(false),
            retry_floor: Mutex::new(None),
            #[cfg(test)]
            fault: Mutex::new(None),
            #[cfg(test)]
            hello_override: Mutex::new(None),
            local_id: Mutex::new(None),
            identified: Mutex::new(None),
            collided: AtomicBool::new(false),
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

    /// The host name the daemon gave in its last adopted hello.
    pub(crate) fn host_name(&self) -> Option<String> {
        let client = self.0.client.lock();
        client.as_ref().map(|c| c.host_name().to_owned())
    }

    /// The `daemon` field of the connection log lines: the id, or `unknown`
    /// for a local daemon that has not answered a hello yet.
    pub(crate) fn log_id(&self) -> String {
        self.daemon_id().unwrap_or_else(|| "unknown".to_owned())
    }

    /// Whether this is the local daemon (not a remote host).
    pub(crate) fn is_local(&self) -> bool {
        self.0.kind.is_local()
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

    /// A remote found to be the local daemon is never `connected`.
    fn blocked_by_collision(&self, state: &DaemonState) -> bool {
        self.0.collided.load(Ordering::SeqCst) && matches!(state, DaemonState::Connected { .. })
    }

    /// Stores and emits, in one hold of the lock so the order is kept.
    pub(super) fn set_state(&self, state: &DaemonState) {
        let mut slot = self.0.state.lock();
        if self.0.removed.load(Ordering::SeqCst) || self.blocked_by_collision(state) {
            return;
        }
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
        if self.0.removed.load(Ordering::SeqCst) || self.blocked_by_collision(state) || !when(&slot)
        {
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
                    | DaemonState::Refused { .. }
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
        if self.0.removed.load(Ordering::SeqCst) {
            return self.state();
        }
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
        // A collision found while this attempt ran: its connection goes.
        self.enforce_collision();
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
        match self.connect_once().await {
            Ok(client) => return Ok(client),
            // Only the local daemon is the app's to start; for a remote one
            // every error, this one too, is classified.
            Err(ConnectError::NotRunning) if self.0.kind.is_local() => {}
            Err(e) => return Err(self.failure_state(&e)),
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
            match self.connect_once().await {
                Ok(client) => return Ok(client),
                Err(ConnectError::NotRunning) => {}
                Err(e) => return Err(classify(&e)),
            }
        }
        Err(DaemonState::Failed {
            message: start_failure(&watch, timings.start_timeout.as_secs()),
        })
    }

    /// What this daemon is told about the app: the local one every
    /// capability, a remote one none.
    fn hello(&self) -> Hello {
        #[cfg(test)]
        if let Some(hello) = self.0.hello_override.lock().clone() {
            return hello;
        }
        if self.0.kind.is_local() {
            app_hello()
        } else {
            remote_hello()
        }
    }

    /// One connect attempt (tests may fail it first, see `Inner::fault`).
    async fn connect_once(&self) -> Result<Client, ConnectError> {
        #[cfg(test)]
        if let Some(error) = self.0.fault.lock().as_ref().and_then(|fault| fault()) {
            return Err(error);
        }
        let hello = self.hello();
        Client::connect(&self.0.endpoint, hello).await
    }

    /// The state a failed connect leaves this daemon in: a local daemon's as
    /// ever, a remote one's by `classify_remote`, which may also set a floor
    /// for the next wait.
    fn failure_state(&self, error: &ConnectError) -> DaemonState {
        match &self.0.kind {
            DaemonKind::Local => classify(error),
            DaemonKind::Remote { daemon_id } => {
                let (state, floor) = classify_remote(error, daemon_id);
                *self.0.retry_floor.lock() = floor;
                state
            }
        }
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
                return Err(wrong_daemon(daemon_id, client.daemon_id()));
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
        // An address that is this computer's own daemon is not a remote host.
        if !inner.kind.is_local() && self.is_local_daemon(client.daemon_id()) {
            return Err(local_collision());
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
            if inner.kind.is_local() {
                (inner.seams.serve_calls)(daemon_id.clone(), receiver);
            } else {
                // A remote daemon is never served the app's window, design
                // pane or files: each call it makes is refused at once. The
                // design tunnel (#992) is app-to-daemon requests only
                // (`design.fetch`), so it needs no capability and serves no
                // client calls.
                inner.runtime.spawn(refuse_calls(receiver));
            }
        }
        // Before the link is installed: a late close of the previous
        // connection compares against this to know it was superseded.
        inner.generation.store(generation, Ordering::SeqCst);
        // Before `connected` is stored, so that event already names it.
        *inner.daemon_id.lock() = Some(daemon_id.clone());
        inner.link.set(Some(Arc::new(SocketLink::new(
            client.clone(),
            inner.runtime.clone(),
            Arc::clone(&inner.page_streams),
        ))));
        let closed = client.closed();
        let build = client.build().to_owned();
        let os = client.os();
        *inner.client.lock() = Some(client);
        // The host may have been removed while this connected: `shut_down`
        // sets the flag before it clears the link, so either it clears what
        // was installed above or this sees the flag and does it.
        if inner.removed.load(Ordering::SeqCst) {
            inner.link.set(None);
            *inner.client.lock() = None;
            return Err(self.state());
        }
        if inner.kind.is_local()
            && let Err(e) = inner.seams.launcher.start_tray()
        {
            tracing::warn!(error = %e, "the tray helper did not start");
        }
        // The local daemon now has an id: a remote that is the same daemon
        // is shut to the refused state.
        if inner.kind.is_local() {
            let hook = inner.identified.lock().clone();
            if let Some(hook) = hook {
                hook(&daemon_id);
            }
        }
        let state = DaemonState::Connected {
            instance_id,
            build,
            generation,
            os,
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
