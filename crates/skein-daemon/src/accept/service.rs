//! [`AcceptService`]: the one owner of the network listener at runtime (#1208).
//! It holds the setting, opens, retries and closes the listener, and serves
//! the `--listen` override the same way. `Daemon::build` makes it, skeind
//! [`start`](AcceptService::start)s it once it serves and
//! [`shutdown`](AcceptService::shutdown)s it.
//!
//! `ops` serialises `set`, and one older than a `set` that has begun to commit
//! is refused `superseded`; `state` is only ever held for a moment, never
//! across an await or an event. The user's workspace-root path may be on a
//! disk that hangs, so it is touched only outside `ops` and off the start.
//!
//! The [`ListenCheck`] reads the disk and is asked each time a listener is
//! about to open: on the blocking pool, and directly in `start`, so that the
//! status is settled before anything is served. Its last answer is what the
//! status reports.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use skein_proto::accept::{ACCEPT_CHANGED_EVENT, AcceptChanged, AcceptStatus};
use tokio::sync::oneshot;

use super::net::{self, PreparedNet};
use super::platform::DATA_DIR_NOT_PRIVATE;
use super::root::{NewRoot, RootCheck, checked_root, new_root};
use super::runner::{Net, Runner};
use super::settings::{self, AcceptSettings};
use crate::client_router::ClientRouter;
use crate::devices::Devices;
use crate::event_seq::SeqEventSink;
use crate::event_sink::emit;
use crate::transport::shutdown::SHUTDOWN_FLUSH_TIMEOUT;
use crate::transport::{DaemonLink, HelloInfo, NetListener};
use crate::workspaces::Workspaces;

/// How long a failed bind waits before the next attempt.
pub const RETRY_EVERY: Duration = Duration::from_secs(5);

/// The refusal code while the daemon may not listen, or `None`. May block.
pub type ListenCheck = Arc<dyn Fn() -> Option<&'static str> + Send + Sync>;

/// What the service is built from.
pub struct AcceptDeps {
    pub data_dir: PathBuf,
    pub workspaces: Workspaces,
    pub devices: Devices,
    pub events: Arc<SeqEventSink>,
    pub clients: Arc<ClientRouter>,
    /// [`super::platform::listen_refusal`] over the data folder.
    pub refusal: ListenCheck,
    pub retry_every: Duration,
}

/// What `accept.set` asks to change; an absent field is unchanged.
#[derive(Debug, Clone, Default)]
pub struct AcceptChange {
    pub enabled: Option<bool>,
    pub address: Option<String>,
    pub port: Option<u16>,
    /// Empty clears it.
    pub workspace_root: Option<String>,
}

/// What [`AcceptService::start`] is told about `--listen`.
pub enum StartListen {
    /// Not given: the setting decides.
    Setting,
    /// Its bound port, to be served.
    Prepared(PreparedNet),
    /// It asked for `addr`, and the check refused before anything was bound.
    Refused {
        addr: SocketAddr,
        code: &'static str,
    },
}

impl From<Option<PreparedNet>> for StartListen {
    fn from(prepared: Option<PreparedNet>) -> Self {
        prepared.map_or(Self::Setting, Self::Prepared)
    }
}

struct State {
    settings: AcceptSettings,
    load_error: Option<String>,
    workspaces: Workspaces,
    /// `--workspace-root` was given.
    root_by_start: bool,
    /// A `set` chose the root, so the stored one's check is out of date.
    root_set: bool,
    root_error: Option<String>,
    /// Receives the remote requests; set by `start`, taken by `shutdown`.
    link: Option<(Arc<dyn DaemonLink>, HelloInfo)>,
    /// The bound `--listen` address.
    by_start: Option<SocketAddr>,
    /// What the last check answered.
    refusal: Option<&'static str>,
    net: Net,
    runner: Option<Runner>,
    stopped: bool,
    /// The number of the newest [`set`](AcceptService::set) whose commit has
    /// begun.
    committed: u64,
}

pub struct AcceptService {
    data_dir: PathBuf,
    devices: Devices,
    events: Arc<SeqEventSink>,
    clients: Arc<ClientRouter>,
    refusal: ListenCheck,
    retry_every: Duration,
    /// The number of the last [`set`](Self::set) called.
    called: AtomicU64,
    root_check: Mutex<RootCheck>,
    ops: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

impl AcceptService {
    /// Loads the settings (blocking); listens only after [`start`](Self::start).
    #[must_use]
    pub fn new(deps: AcceptDeps) -> Self {
        let (settings, load_error) = settings::load(&deps.data_dir);
        let root_by_start = deps.workspaces.root().is_some();
        Self {
            state: Mutex::new(State {
                settings,
                load_error,
                workspaces: deps.workspaces,
                root_by_start,
                root_set: false,
                root_error: None,
                link: None,
                by_start: None,
                refusal: None,
                net: Net::Off,
                runner: None,
                stopped: false,
                committed: 0,
            }),
            data_dir: deps.data_dir,
            devices: deps.devices,
            events: deps.events,
            clients: deps.clients,
            refusal: deps.refusal,
            retry_every: deps.retry_every,
            called: AtomicU64::new(0),
            root_check: Mutex::new(Arc::new(checked_root)),
            ops: tokio::sync::Mutex::new(()),
        }
    }

    /// Takes the daemon's final workspace handle. One that already has a root
    /// is `--workspace-root`'s. Call before [`start`](Self::start).
    pub(crate) fn use_workspaces(&self, workspaces: Workspaces) {
        let mut state = self.state.lock();
        state.root_by_start = workspaces.root().is_some();
        state.workspaces = workspaces;
    }

    /// Opens the listener: `--listen`'s when `listen` names one, else what the
    /// setting says. A refused `--listen` address opens none, and a prepared
    /// listener is then closed unserved. The stored workspace root is applied
    /// once it has been checked. Waits for neither a bind nor that check, and never fails. Only
    /// the first call counts, none after `shutdown`. Must run inside a tokio
    /// runtime.
    pub fn start(
        self: &Arc<Self>,
        link: Arc<dyn DaemonLink>,
        info: HelloInfo,
        listen: impl Into<StartListen>,
    ) {
        {
            let mut state = self.state.lock();
            if state.stopped || state.link.is_some() {
                return;
            }
            state.link = Some((link.clone(), info.clone()));
        }
        self.check_stored_root();
        let prepared = match listen.into() {
            StartListen::Setting => None,
            StartListen::Prepared(prepared) => Some(prepared),
            StartListen::Refused { addr, code } => return self.refuse_start_command(addr, code),
        };
        if let Some(prepared) = prepared {
            let addr = prepared.addr();
            // Blocks, like the rest of the daemon's start, so the status is
            // settled when this returns.
            if let Some(code) = (self.refusal)() {
                return self.refuse_start_command(addr, code);
            }
            let listener = self.listener(prepared, link, info);
            let (close, closing) = oneshot::channel::<()>();
            let task = tokio::spawn(listener.serve_until(async {
                let _ = closing.await;
            }));
            {
                let mut state = self.state.lock();
                state.by_start = Some(addr);
                state.runner = Some(Runner { addr, close, task });
            }
            self.set_net(Net::Listening(addr));
            return;
        }
        if let Some(addr) = self.wanted() {
            // Before anything is served: a wanted listener never reads as off.
            if let Some(code) = (self.refusal)() {
                tracing::warn!(code, "accept settings: on, but this daemon may not listen");
                self.note_refusal(Some(code));
                return self.set_net(Net::Refused);
            }
            self.set_net(Net::Pending);
            drop(self.spawn_runner(addr));
        }
    }

    /// `--listen` asked for `addr` and may not have it: no listener, and the
    /// start command still decides.
    fn refuse_start_command(&self, addr: SocketAddr, code: &'static str) {
        tracing::warn!(
            code,
            %addr,
            data_dir = %self.data_dir.display(),
            "--listen: other accounts can reach the data folder, or its access rights cannot be \
             read, so there is no network listener; fix the folder and restart skeind"
        );
        self.state.lock().by_start = Some(addr);
        self.note_refusal(Some(code));
    }

    /// The setting and where the listener stands.
    #[must_use]
    pub fn status(&self) -> AcceptStatus {
        let connected = self.devices.connected_device_count();
        let app_connected = self.clients.has_local_view_client();
        let state = self.state.lock();
        let settings = &state.settings;
        let (address, port) = match state.by_start {
            Some(a) => (Some(a.ip()), a.port()),
            None => (settings.address, settings.port),
        };
        let workspace_root = if state.root_by_start {
            state.workspaces.root()
        } else {
            settings.workspace_root.clone()
        };
        let (accept_state, listening, retry_error) = state.net.shown();
        let no_address =
            (state.by_start.is_none() && settings.enabled && settings.address.is_none())
                .then(|| "accepting connections is on, but no address is set".to_owned());
        AcceptStatus {
            enabled: settings.enabled,
            address: address.map(|a| a.to_string()),
            port,
            workspace_root: workspace_root.map(|p| p.to_string_lossy().into_owned()),
            state: accept_state,
            listening,
            error: retry_error
                .or_else(|| state.load_error.clone())
                .or(no_address),
            workspace_root_error: state.root_error.clone(),
            set_by_start_command: state.by_start.is_some(),
            workspace_root_set_by_start_command: state.root_by_start,
            unsupported: state.refusal.map(str::to_owned),
            connected_devices: u32::try_from(connected).unwrap_or(u32::MAX),
            app_connected,
        }
    }

    /// The bound address, while listening.
    #[must_use]
    pub fn listening(&self) -> Option<SocketAddr> {
        match self.state.lock().net {
            Net::Listening(a) => Some(a),
            Net::Off | Net::Refused | Net::Pending | Net::Retrying(_) => None,
        }
    }

    /// Changes the setting and applies it. Runs in its own task, so a dropped
    /// caller cannot leave it half done. Turning on or rebinding returns
    /// after the first bind attempt.
    ///
    /// # Errors
    /// A refusal code, `superseded` when a later call began to commit while
    /// this one waited; nothing has changed then, except that turning off has
    /// happened even when the answer is `save_failed`.
    pub async fn set(self: &Arc<Self>, change: AcceptChange) -> Result<AcceptStatus, String> {
        // Taken before the task, so numbers follow the order of the calls.
        let number = self.called.fetch_add(1, Ordering::Relaxed) + 1;
        let this = Arc::clone(self);
        tokio::spawn(async move { this.apply(number, change).await })
            .await
            .map_err(|e| format!("accept.set did not finish: {e}"))?
    }

    /// Closes the listener for good and refuses later [`set`](Self::set)s.
    pub async fn shutdown(&self) {
        let (runner, link) = {
            let mut state = self.state.lock();
            state.stopped = true;
            (state.runner.take(), state.link.take())
        };
        if let Some(runner) = runner {
            runner.close().await;
        }
        // Waits out a `set` that was closing the listener itself, as long as
        // the listener may take to close.
        let grace = SHUTDOWN_FLUSH_TIMEOUT + Duration::from_millis(500);
        let ops = tokio::time::timeout(grace, self.ops.lock()).await;
        if ops.is_err() {
            tracing::warn!("a change of the accept setting did not finish in time");
        }
        self.set_net(Net::Off);
        // The link holds the dispatcher, which holds this service.
        drop(link);
    }

    async fn apply(
        self: Arc<Self>,
        number: u64,
        change: AcceptChange,
    ) -> Result<AcceptStatus, String> {
        self.refuse_early(&change)?;
        // Before `ops`: the path's disk may hang.
        let check = Arc::clone(&self.root_check.lock());
        let root = new_root(change.workspace_root.clone(), check).await?;
        let _ops = self.ops.lock().await;
        self.refuse_early(&change)?;
        if number < self.state.lock().committed {
            return Err("superseded".to_owned());
        }
        if change.enabled == Some(true)
            && let Some(code) = self.listen_refusal().await
        {
            // A listener opened while the check passed must not outlive it.
            let runner = self.state.lock().runner.take();
            self.close_runner(runner, Net::Refused).await;
            return Err(code.to_owned());
        }
        self.validate(&change)?;
        let nothing = change.enabled.is_none()
            && change.address.is_none()
            && change.port.is_none()
            && root.is_none();
        if nothing {
            return Ok(self.status());
        }
        let before = self.status();
        // Before the commit: an off whose save fails supersedes too.
        self.state.lock().committed = number;
        let result = self.commit(&change, root).await;
        if self.status() != before {
            self.announce();
        }
        result.map(|()| self.status())
    }

    /// The refusals that need no look at what `change` asks for.
    fn refuse_early(&self, change: &AcceptChange) -> Result<(), String> {
        let state = self.state.lock();
        if state.stopped {
            return Err("shutting_down".to_owned());
        }
        let listener =
            change.enabled.is_some() || change.address.is_some() || change.port.is_some();
        if (listener && state.by_start.is_some())
            || (change.workspace_root.is_some() && state.root_by_start)
        {
            return Err("set_by_start_command".to_owned());
        }
        Ok(())
    }

    /// Checks the rest of `change` before anything moves.
    fn validate(&self, change: &AcceptChange) -> Result<(), String> {
        let address = parse_address(change.address.as_deref())?;
        if change.port == Some(0) {
            return Err("invalid_port".to_owned());
        }
        if change.enabled == Some(true)
            && address.is_none()
            && self.state.lock().settings.address.is_none()
        {
            return Err("address_required".to_owned());
        }
        Ok(())
    }

    async fn commit(
        self: &Arc<Self>,
        change: &AcceptChange,
        root: Option<NewRoot>,
    ) -> Result<(), String> {
        // Off takes effect first: it must hold even if the save fails.
        if change.enabled == Some(false) {
            self.state.lock().settings.enabled = false;
            self.reconcile().await;
            // Nothing asks to listen, so the last refusal is history.
            self.note_refusal(None);
        }
        let mut next = self.state.lock().settings.clone();
        next.enabled = change.enabled.unwrap_or(next.enabled);
        next.address = parse_address(change.address.as_deref())?.or(next.address);
        next.port = change.port.unwrap_or(next.port);
        if let Some(NewRoot(root)) = &root {
            next.workspace_root.clone_from(root);
        }
        let (data_dir, stored) = (self.data_dir.clone(), next.clone());
        tokio::task::spawn_blocking(move || settings::save(&data_dir, &stored))
            .await
            .map_err(|e| format!("save_failed: {e}"))?
            .map_err(|e| format!("save_failed: {e}"))?;
        {
            let mut state = self.state.lock();
            state.settings = next;
            state.load_error = None;
            if let Some(NewRoot(root)) = root {
                state.workspaces.install_canonical(root);
                state.root_set = true;
                state.root_error = None;
            }
        }
        self.reconcile().await;
        Ok(())
    }

    /// The address the setting says to listen on, if any.
    fn wanted(&self) -> Option<SocketAddr> {
        let state = self.state.lock();
        if !state.settings.enabled {
            return None;
        }
        let address = state.settings.address?;
        Some(SocketAddr::new(address, state.settings.port))
    }

    /// Brings the listener to what [`wanted`](Self::wanted) says, leaving an
    /// unchanged one and `--listen`'s alone. Call with `ops` held.
    async fn reconcile(self: &Arc<Self>) {
        let wanted = self.wanted();
        let (old, then) = {
            let mut state = self.state.lock();
            if state.stopped || state.by_start.is_some() {
                return;
            }
            if wanted.is_some()
                && state.runner.as_ref().map(|r| r.addr) == wanted
                && state.net != Net::Refused
            {
                return;
            }
            let then = match (wanted, &state.net) {
                (None, _) | (Some(_), Net::Off) => Net::Off,
                (Some(_), Net::Refused) => Net::Refused,
                (Some(_), _) => Net::Pending,
            };
            (state.runner.take(), then)
        };
        if then == Net::Pending {
            // Before the close: `listening` must not name a closing listener.
            self.set_net(Net::Pending);
        }
        self.close_runner(old, then).await;
        if let Some(first) = wanted.and_then(|addr| self.spawn_runner(addr)) {
            // An error means it was closed before its first attempt ended.
            let _ = first.await;
        }
    }

    /// Closes `old`, its connections with it, and only then shows `net`: the
    /// closing task may still report its own. Call with `ops` held.
    async fn close_runner(&self, old: Option<Runner>, net: Net) {
        if let Some(old) = old {
            old.close().await;
        }
        self.set_net(net);
    }

    /// Starts the retry loop for `addr`; the receiver resolves after its first
    /// attempt. `None` before `start` and after `shutdown`.
    fn spawn_runner(self: &Arc<Self>, addr: SocketAddr) -> Option<oneshot::Receiver<()>> {
        let mut state = self.state.lock();
        if state.stopped {
            return None;
        }
        let (link, info) = state.link.clone()?;
        let (close, closing) = oneshot::channel();
        let (attempted, first) = oneshot::channel();
        let task = tokio::spawn(Arc::clone(self).run(addr, link, info, closing, attempted));
        state.runner = Some(Runner { addr, close, task });
        Some(first)
    }

    async fn run(
        self: Arc<Self>,
        addr: SocketAddr,
        link: Arc<dyn DaemonLink>,
        info: HelloInfo,
        mut closing: oneshot::Receiver<()>,
        attempted: oneshot::Sender<()>,
    ) {
        let mut attempted = Some(attempted);
        let mut last_error = None;
        let prepared = loop {
            let refusal = tokio::select! {
                _ = &mut closing => return,
                r = self.listen_refusal() => r,
            };
            if let Some(code) = refusal {
                tracing::warn!(code, "accept settings: on, but this daemon may not listen");
                self.set_net(Net::Refused);
                if let Some(tx) = attempted.take() {
                    let _ = tx.send(());
                }
                return;
            }
            let result = tokio::select! {
                _ = &mut closing => return,
                r = net::prepare(addr, &self.data_dir) => r,
            };
            let error = match result {
                Ok(prepared) => break prepared,
                Err(e) => e,
            };
            if last_error.as_ref() != Some(&error) {
                tracing::warn!(%error, "accepting connections failed, retrying");
                last_error = Some(error.clone());
            }
            self.set_net(Net::Retrying(error));
            if let Some(tx) = attempted.take() {
                let _ = tx.send(());
            }
            tokio::select! {
                _ = &mut closing => return,
                () = tokio::time::sleep(self.retry_every) => {}
            }
        };
        let bound = prepared.addr();
        let listener = self.listener(prepared, link, info);
        self.set_net(Net::Listening(bound));
        if let Some(tx) = attempted.take() {
            let _ = tx.send(());
        }
        listener
            .serve_until(async {
                let _ = closing.await;
            })
            .await;
    }

    /// Asks the check on the blocking pool and keeps its answer. One that
    /// does not finish refuses. Never call with `state` held.
    async fn listen_refusal(&self) -> Option<&'static str> {
        let check = Arc::clone(&self.refusal);
        let code = tokio::task::spawn_blocking(move || check())
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the check of the data folder did not finish");
                Some(DATA_DIR_NOT_PRIVATE)
            });
        self.note_refusal(code);
        code
    }

    fn note_refusal(&self, code: Option<&'static str>) {
        {
            let mut state = self.state.lock();
            if state.refusal == code {
                return;
            }
            state.refusal = code;
        }
        self.announce();
    }

    fn listener(
        &self,
        prepared: PreparedNet,
        link: Arc<dyn DaemonLink>,
        info: HelloInfo,
    ) -> NetListener {
        prepared.listener(
            link,
            info,
            Arc::clone(&self.events),
            Arc::clone(&self.clients),
            self.devices.clone(),
        )
    }

    /// Checks the stored root on the blocking pool, unless `--workspace-root`
    /// was given, and then applies it.
    fn check_stored_root(self: &Arc<Self>) {
        let root = {
            let state = self.state.lock();
            if state.root_by_start {
                return;
            }
            let Some(root) = state.settings.workspace_root.clone() else {
                return;
            };
            root
        };
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let checked = tokio::task::spawn_blocking(move || {
                if root.is_absolute() {
                    checked_root(&root)
                } else {
                    Err(format!("workspace root {} is not absolute", root.display()))
                }
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            this.apply_checked_root(checked);
        });
    }

    /// What the check of the stored root found; a `set` in between wins. An
    /// unusable one leaves no root.
    pub(super) fn apply_checked_root(&self, checked: Result<PathBuf, String>) {
        {
            let mut state = self.state.lock();
            if state.stopped || state.root_set {
                return;
            }
            match checked {
                Ok(root) => return state.workspaces.install_canonical(Some(root)),
                Err(e) => {
                    tracing::warn!(error = %e, "accept settings: the stored workspace root is unusable");
                    state.root_error = Some(e);
                }
            }
        }
        self.announce();
    }

    fn set_net(&self, net: Net) {
        {
            let mut state = self.state.lock();
            if state.net == net {
                return;
            }
            state.net = net;
        }
        self.announce();
    }

    fn announce(&self) {
        if let Err(e) = emit(
            self.events.as_ref(),
            ACCEPT_CHANGED_EVENT,
            &AcceptChanged {},
        ) {
            tracing::warn!(error = %e, "accept-changed was not delivered");
        }
    }

    /// Replaces the check of a root that `set` names.
    #[cfg(test)]
    pub(super) fn use_root_check(&self, check: RootCheck) {
        *self.root_check.lock() = check;
    }

    /// Makes a daemon that runs no listener look as if it did, or did not.
    #[cfg(test)]
    pub(crate) fn fake_listening(&self, addr: Option<SocketAddr>) {
        self.state.lock().net = addr.map_or(Net::Off, Net::Listening);
    }
}

fn parse_address(address: Option<&str>) -> Result<Option<IpAddr>, String> {
    address
        .map(|a| a.parse::<IpAddr>().map(|ip| ip.to_canonical()))
        .transpose()
        .map_err(|_| "invalid_address".to_owned())
}
