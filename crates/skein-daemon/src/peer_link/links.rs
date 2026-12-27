//! [`PeerLinks`]: every link this daemon dials, the operations on them and
//! the state each is in.
//!
//! Two locks. `ops` serialises the operations, so file and memory cannot
//! disagree. `state` is short-held; events go out under it, so they are in
//! the order the states happened (the sink must not block or call back). No
//! `DaemonLink` handle is ever dropped under `state`: it can own the last
//! reference to this `PeerLinks`, whose drop takes the lock.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use skein_client::{CONNECTION_CLOSED, Client, ConnectError};
use skein_proto::peer::PeerRequest;
use skein_proto::peers::{
    PEERS_CHANGED_EVENT, PeerChange, PeerDirection, PeerEntry, PeerLinkState, PeersChanged,
};
use skein_proto::request::PeerLink;
use skein_proto::wire::{Endpoint, Hello, RemoteEndpoint};
use skein_proto::{Request, Response};
use tokio::task::AbortHandle;

use super::dial;
use super::outcome::Timings;
use super::store::{DEFAULT_LABEL, Loaded, PeerRecord, PeerStore};
use crate::client_router::LiveHook;
use crate::event_sink::{SharedEventSink, emit};
use crate::peer_ids::canonical_daemon_id;
use crate::transport::DaemonLink;

#[cfg(test)]
mod tests;

const UNKNOWN_DAEMON: &str = "unknown_daemon";
const SAVE_FAILED: &str = "the link could not be saved";
const DELETE_FAILED: &str = "the link could not be deleted";

/// The connect step, replaceable in tests.
pub(super) type Connect = Arc<
    dyn Fn(RemoteEndpoint, Hello) -> BoxFuture<'static, Result<Client, ConnectError>> + Send + Sync,
>;

/// Why a [`PeerLinks::request`] got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerCallError {
    UnknownDaemon,
    /// Not sent: there is no live connection.
    Offline,
    /// Not sent: the other side speaks another protocol version.
    Incompatible,
    /// Sent, or possibly sent: the other side may have done it.
    OutcomeUnknown,
}

impl fmt::Display for PeerCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownDaemon => UNKNOWN_DAEMON,
            Self::Offline => "daemon_offline",
            Self::Incompatible => "daemon_incompatible",
            Self::OutcomeUnknown => "outcome_unknown",
        })
    }
}

impl std::error::Error for PeerCallError {}

/// A link's state and, for `refused`, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Status {
    pub(super) state: PeerLinkState,
    pub(super) reason: Option<&'static str>,
}

impl Status {
    pub(super) fn of(state: PeerLinkState) -> Self {
        Self {
            state,
            reason: None,
        }
    }

    pub(super) fn refused(reason: &'static str) -> Self {
        Self {
            state: PeerLinkState::Refused,
            reason: Some(reason),
        }
    }
}

struct Entry {
    /// The stored link, or why its file is unusable.
    link: Result<PeerRecord, &'static str>,
    status: Status,
    /// Names the dial task that may still change this entry.
    generation: u64,
    task: Option<AbortHandle>,
    /// The live connection.
    client: Option<Client>,
}

impl Entry {
    fn label(&self) -> &str {
        self.link.as_ref().map_or(DEFAULT_LABEL, |r| &r.label)
    }

    /// Ends the dial task and the connection.
    fn end(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.client = None;
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.end();
    }
}

#[derive(Default)]
struct State {
    links: BTreeMap<String, Entry>,
    /// Receives the peers' requests; set by `start`, cleared by `stop`.
    link: Option<Arc<dyn DaemonLink>>,
    stopped: bool,
    last_generation: u64,
}

/// What the dial tasks share with [`PeerLinks`].
pub(super) struct Shared {
    pub(super) own_id: String,
    pub(super) timings: Timings,
    pub(super) connect: Connect,
    store: PeerStore,
    /// The peer files were not all read at start.
    load_incomplete: bool,
    sink: SharedEventSink,
    runtime: tokio::runtime::Handle,
    ops: Mutex<()>,
    state: Mutex<State>,
    live_hook: OnceLock<LiveHook>,
    unlinked_hook: OnceLock<LiveHook>,
}

impl Shared {
    /// The receiver of the peer's requests, `None` once the task of
    /// `generation` has been replaced, paused, unlinked or stopped.
    pub(super) fn link_if_current(
        &self,
        daemon_id: &str,
        generation: u64,
    ) -> Option<Arc<dyn DaemonLink>> {
        let state = self.state.lock();
        let entry = state.links.get(daemon_id)?;
        (entry.generation == generation)
            .then(|| state.link.clone())
            .flatten()
    }

    /// A dial task's state change, with the connection when it is live.
    /// `false`, and nothing happens, when the task is no longer current.
    pub(super) fn report(
        &self,
        daemon_id: &str,
        generation: u64,
        status: Status,
        client: Option<Client>,
    ) -> bool {
        let mut state = self.state.lock();
        if state.stopped {
            return false;
        }
        let Some(entry) = state.links.get_mut(daemon_id) else {
            return false;
        };
        if entry.generation != generation {
            return false;
        }
        entry.client = client;
        if entry.status != status {
            entry.status = status;
            self.announce(daemon_id, entry.label(), PeerChange::State, Some(status));
            drop(state);
            if status.state == PeerLinkState::Live
                && let Some(hook) = self.live_hook.get()
            {
                hook(daemon_id);
            }
        }
        true
    }

    /// Call with `state` locked.
    fn announce(&self, daemon_id: &str, label: &str, change: PeerChange, status: Option<Status>) {
        let payload = PeersChanged {
            daemon_id: daemon_id.to_owned(),
            label: label.to_owned(),
            change,
            state: status.map(|s| s.state),
            reason: status.and_then(|s| s.reason).map(str::to_owned),
        };
        if let Err(e) = emit(self.sink.as_ref(), PEERS_CHANGED_EVENT, &payload) {
            tracing::warn!(error = %e, ?change, "peers-changed was not delivered");
        }
    }

    /// A new generation for `daemon_id`, with a dial task when the link is
    /// enabled and dialing has started. The status is left to the caller.
    fn respawn(self: &Arc<Self>, state: &mut State, daemon_id: &str) -> bool {
        state.last_generation += 1;
        let generation = state.last_generation;
        let dialing = state.link.is_some() && !state.stopped;
        let Some(entry) = state.links.get_mut(daemon_id) else {
            return false;
        };
        entry.end();
        entry.generation = generation;
        let Ok(record) = &entry.link else {
            return false;
        };
        if !dialing || !record.enabled {
            return false;
        }
        let task = dial::run(
            Arc::clone(self),
            daemon_id.to_owned(),
            generation,
            record.endpoint(),
        );
        entry.task = Some(self.runtime.spawn(task).abort_handle());
        true
    }

    /// The status of an enabled or paused link that was just (re)started.
    fn fresh_status(enabled: bool, dialing: bool) -> Status {
        Status::of(match (enabled, dialing) {
            (false, _) => PeerLinkState::Paused,
            (true, true) => PeerLinkState::Connecting,
            (true, false) => PeerLinkState::Offline,
        })
    }

    /// The stored record of `daemon_id` (canonical), if usable.
    fn record(&self, daemon_id: &str) -> Option<Result<PeerRecord, &'static str>> {
        self.state
            .lock()
            .links
            .get(daemon_id)
            .map(|e| e.link.clone())
    }
}

/// The links this daemon dials.
pub struct PeerLinks {
    shared: Arc<Shared>,
}

impl PeerLinks {
    /// Reads the peer files (blocking); dials nothing until [`start`](Self::start).
    #[must_use]
    pub fn new(
        data_dir: &Path,
        own_daemon_id: &str,
        sink: SharedEventSink,
        runtime: tokio::runtime::Handle,
        timings: Timings,
    ) -> Self {
        let connect: Connect = Arc::new(|endpoint, hello| {
            Box::pin(async move { Client::connect(&Endpoint::Remote(endpoint), hello).await })
        });
        Self::with_connect(data_dir, own_daemon_id, sink, runtime, timings, connect)
    }

    fn with_connect(
        data_dir: &Path,
        own_daemon_id: &str,
        sink: SharedEventSink,
        runtime: tokio::runtime::Handle,
        timings: Timings,
        connect: Connect,
    ) -> Self {
        let own_id =
            canonical_daemon_id(own_daemon_id).unwrap_or_else(|_| own_daemon_id.to_owned());
        let store = PeerStore::new(data_dir);
        let mut state = State::default();
        let (found, complete) = store.load_all(&own_id);
        for loaded in found {
            let daemon_id = loaded.daemon_id().to_owned();
            let (link, status) = match loaded {
                Loaded::Record(r) => {
                    let status = Shared::fresh_status(r.enabled, false);
                    (Ok(r), status)
                }
                Loaded::Bad { reason, .. } => (Err(reason), Status::refused(reason)),
            };
            let entry = Entry {
                link,
                status,
                generation: 0,
                task: None,
                client: None,
            };
            state.links.insert(daemon_id, entry);
        }
        Self {
            shared: Arc::new(Shared {
                own_id,
                timings,
                connect,
                store,
                load_incomplete: !complete,
                sink,
                runtime,
                ops: Mutex::new(()),
                state: Mutex::new(state),
                live_hook: OnceLock::new(),
                unlinked_hook: OnceLock::new(),
            }),
        }
    }

    /// Starts dialing every enabled link. `link` receives the peers'
    /// requests. Only the first call counts, and none after `stop`.
    pub fn start(&self, link: Arc<dyn DaemonLink>) {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let mut state = shared.state.lock();
        if state.stopped || state.link.is_some() {
            drop(state);
            drop(link);
            return;
        }
        state.link = Some(link);
        let ids: Vec<String> = state.links.keys().cloned().collect();
        for id in ids {
            if shared.respawn(&mut state, &id)
                && let Some(entry) = state.links.get_mut(&id)
            {
                entry.status = Status::of(PeerLinkState::Connecting);
                shared.announce(&id, entry.label(), PeerChange::State, Some(entry.status));
            }
        }
    }

    /// Ends all dialing and connections, for shutdown. Final.
    pub fn stop(&self) {
        let link = {
            let mut state = self.shared.state.lock();
            state.stopped = true;
            for entry in state.links.values_mut() {
                entry.end();
            }
            state.link.take()
        };
        drop(link);
    }

    /// Stores the link and dials it, replacing an earlier link to that daemon:
    /// rooms off, enabled.
    ///
    /// # Errors
    /// `invalid_id`, `self_link`, `invalid_link`, or a failed write.
    pub fn link(&self, link: PeerLink, now_ms: i64) -> Result<(), String> {
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let record = PeerRecord::from_link(link, &shared.own_id, now_ms)?;
        save(&shared.store, &record)?;
        let daemon_id = record.daemon_id.clone();
        let label = record.label.clone();
        let mut state = shared.state.lock();
        let entry = Entry {
            link: Ok(record),
            status: Status::of(PeerLinkState::Offline),
            generation: 0,
            task: None,
            client: None,
        };
        state.links.insert(daemon_id.clone(), entry);
        let dialing = shared.respawn(&mut state, &daemon_id);
        let status = Shared::fresh_status(true, dialing);
        if let Some(entry) = state.links.get_mut(&daemon_id) {
            entry.status = status;
        }
        shared.announce(&daemon_id, &label, PeerChange::Linked, Some(status));
        Ok(())
    }

    /// Deletes the file and ends the connection. Works on an unusable file.
    ///
    /// # Errors
    /// `invalid_id`, `unknown_daemon`, or a failed delete.
    pub fn unlink(&self, daemon_id: &str) -> Result<(), String> {
        let id = canonical_daemon_id(daemon_id)?;
        let shared = &self.shared;
        let ops = shared.ops.lock();
        if shared.record(&id).is_none() {
            return Err(UNKNOWN_DAEMON.into());
        }
        shared.store.delete(&id).map_err(|e| {
            tracing::warn!(daemon_id = %id, kind = ?e.kind(), "peers: delete failed");
            DELETE_FAILED.to_owned()
        })?;
        let mut state = shared.state.lock();
        if let Some(entry) = state.links.remove(&id) {
            shared.announce(&id, entry.label(), PeerChange::Unlinked, None);
        }
        drop(state);
        drop(ops);
        if let Some(hook) = shared.unlinked_hook.get() {
            hook(&id);
        }
        Ok(())
    }

    /// Pauses or resumes a link (D8). The current value again does nothing,
    /// also on a refused link: the app resends it on every connect.
    ///
    /// # Errors
    /// `invalid_id`, `unknown_daemon`, the reason an unusable file is refused,
    /// or a failed write.
    pub fn set_enabled(&self, daemon_id: &str, enabled: bool, now_ms: i64) -> Result<(), String> {
        let id = canonical_daemon_id(daemon_id)?;
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let mut record = shared.record(&id).ok_or(UNKNOWN_DAEMON)??;
        if record.enabled == enabled {
            return Ok(());
        }
        record.enabled = enabled;
        record.changed_ms = now_ms;
        save(&shared.store, &record)?;
        let label = record.label.clone();
        let mut state = shared.state.lock();
        if let Some(entry) = state.links.get_mut(&id) {
            entry.link = Ok(record);
        }
        let dialing = shared.respawn(&mut state, &id);
        let status = Shared::fresh_status(enabled, dialing);
        if let Some(entry) = state.links.get_mut(&id) {
            entry.status = status;
        }
        let change = if enabled {
            PeerChange::Resumed
        } else {
            PeerChange::Paused
        };
        shared.announce(&id, &label, change, Some(status));
        Ok(())
    }

    /// The rooms switch of a dialed link, without reconnecting. `false` when
    /// there is no usable link to that daemon here.
    ///
    /// # Errors
    /// `invalid_id`, or a failed write.
    pub fn set_rooms(&self, daemon_id: &str, allowed: bool, now_ms: i64) -> Result<bool, String> {
        let id = canonical_daemon_id(daemon_id)?;
        let shared = &self.shared;
        let _ops = shared.ops.lock();
        let Some(Ok(mut record)) = shared.record(&id) else {
            return Ok(false);
        };
        if record.rooms_allowed == allowed {
            return Ok(true);
        }
        record.rooms_allowed = allowed;
        record.changed_ms = now_ms;
        save(&shared.store, &record)?;
        let label = record.label.clone();
        let mut state = shared.state.lock();
        if let Some(entry) = state.links.get_mut(&id) {
            entry.link = Ok(record);
        }
        let change = if allowed {
            PeerChange::RoomsOn
        } else {
            PeerChange::RoomsOff
        };
        shared.announce(&id, &label, change, None);
        Ok(true)
    }

    /// Sets the hook told of each link that becomes live, its connection
    /// already usable. Only the first call counts; set it before `start`.
    pub fn set_live_hook(&self, hook: LiveHook) {
        let _ = self.shared.live_hook.set(hook);
    }

    /// Sets the hook told of each link that was unlinked, with no lock
    /// held. Only the first call counts.
    pub fn set_unlinked_hook(&self, hook: LiveHook) {
        let _ = self.shared.unlinked_hook.set(hook);
    }

    /// Whether there is a live connection to `daemon_id`.
    #[must_use]
    pub fn is_live(&self, daemon_id: &str) -> bool {
        let state = self.shared.state.lock();
        state
            .links
            .get(daemon_id)
            .is_some_and(|e| e.client.is_some())
    }

    /// This daemon's own id.
    #[must_use]
    pub fn own_id(&self) -> &str {
        &self.shared.own_id
    }

    /// Whether `daemon_id` is dialed, in any state.
    #[must_use]
    pub fn has_link(&self, daemon_id: &str) -> bool {
        self.shared.state.lock().links.contains_key(daemon_id)
    }

    /// Whether the peer files could not all be read at start, so that no link
    /// here does not mean that none is stored.
    #[must_use]
    pub fn load_incomplete(&self) -> bool {
        self.shared.load_incomplete
    }

    /// The label of the usable link to `daemon_id`.
    #[must_use]
    pub fn label(&self, daemon_id: &str) -> Option<String> {
        let record = self.shared.record(daemon_id)?.ok()?;
        Some(record.label)
    }

    /// Every dialed link, ordered by daemon id.
    #[must_use]
    pub fn entries(&self) -> Vec<PeerEntry> {
        let state = self.shared.state.lock();
        state
            .links
            .iter()
            .map(|(id, e)| PeerEntry {
                daemon_id: id.clone(),
                label: e.label().to_owned(),
                direction: PeerDirection::Dialed,
                credential_id: None,
                minted_by_device_id: None,
                state: e.status.state,
                reason: e.status.reason.map(str::to_owned),
                rooms_allowed: e.link.as_ref().is_ok_and(|r| r.rooms_allowed),
                changed_ms: e
                    .link
                    .as_ref()
                    .map_or(0, |r| u64::try_from(r.changed_ms).unwrap_or(0)),
            })
            .collect()
    }

    /// Sends `request` over the live connection to `daemon_id`.
    ///
    /// # Errors
    /// See [`PeerCallError`]. The other daemon's own refusal is `Ok(Err(_))`.
    pub async fn request(
        &self,
        daemon_id: &str,
        request: PeerRequest,
        timeout: Duration,
    ) -> Result<Response, PeerCallError> {
        let client = {
            let state = self.shared.state.lock();
            let entry = state
                .links
                .get(daemon_id)
                .ok_or(PeerCallError::UnknownDaemon)?;
            match (&entry.client, entry.status.state) {
                (Some(client), _) => client.clone(),
                (None, PeerLinkState::Incompatible) => return Err(PeerCallError::Incompatible),
                (None, _) => return Err(PeerCallError::Offline),
            }
        };
        let answer = client.request(Request::Peer(request));
        // The future does not need the handle, and holding it would keep a
        // connection open that a pause or unlink means to close.
        drop(client);
        match tokio::time::timeout(timeout, answer).await {
            Err(_) => Err(PeerCallError::OutcomeUnknown),
            Ok(Err(e)) if e == CONNECTION_CLOSED => Err(PeerCallError::OutcomeUnknown),
            Ok(response) => Ok(response),
        }
    }
}

impl Drop for PeerLinks {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The failure is logged by kind only and reported without path or content.
fn save(store: &PeerStore, record: &PeerRecord) -> Result<(), String> {
    store.save(record).map_err(|e| {
        tracing::warn!(daemon_id = %record.daemon_id, kind = ?e.kind(), "peers: save failed");
        SAVE_FAILED.to_owned()
    })
}
