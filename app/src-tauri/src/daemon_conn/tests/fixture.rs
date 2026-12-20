//! A restartable fake skeind, a recording launcher and the rig around them.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use skein_daemon::agent_api::client::{ClientRequests, WebviewCapture};
use skein_daemon::agent_api::state::AgentRequest;
use skein_daemon::client_router::{ClientRouter, first_success};
use skein_daemon::dispatch::ClientStream;
use skein_daemon::event_seq::SeqEventSink;
use skein_daemon::event_sink::EventSink;
use skein_daemon::lifecycle::DAEMON_STOPPING_EVENT;
use skein_daemon::transport::{DaemonLink, HelloInfo, SocketServer};
use skein_proto::request::DaemonRequest;
use skein_proto::wire::{Capability, Endpoint};
use skein_proto::{Reply, Request, Response};

use crate::daemon_conn::{CallServer, DaemonStateEvent};
use crate::daemon_conn::{
    ChildWatch, Config, DaemonKind, DaemonProcess, DaemonState, Launcher, Seams, Supervisor,
    Timings,
};
use crate::socket_test_support::{NoEvents, wait_until};

/// The build string the supervisor under test expects.
pub(super) const APP_BUILD: &str = "app-build";

/// The persistent id every fake daemon answers its hello with.
pub(super) const DAEMON_ID: &str = "test-daemon";

#[cfg(windows)]
fn new_endpoint() -> (Endpoint, ()) {
    use std::sync::atomic::AtomicU32;

    static N: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        r"\\.\pipe\skein-daemon-conn-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    (Endpoint::Pipe(name), ())
}

#[cfg(unix)]
fn new_endpoint() -> (Endpoint, tempfile::TempDir) {
    let dir = tempfile::Builder::new().prefix("sk").tempdir().unwrap();
    (Endpoint::Socket(dir.path().join("run").join("s.sock")), dir)
}

/// What a test may swap in for the Rig's defaults.
pub(super) struct Hooks {
    /// Where the app forwards a daemon's events.
    pub(super) events: skein_daemon::event_sink::SharedEventSink,
    /// Takes the daemon-to-client calls; `None` = count and drain them.
    pub(super) serve_calls: Option<CallServer>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            events: Arc::new(NoEvents),
            serve_calls: None,
        }
    }
}

/// No in-process client: only socket peers answer the fake's calls.
struct NoLocalClient;

impl ClientRequests for NoLocalClient {
    fn is_attached(&self) -> bool {
        false
    }

    fn send(&self, _: &AgentRequest) -> Result<(), String> {
        Err("no in-process client".to_owned())
    }
}

impl WebviewCapture for NoLocalClient {
    fn capture(
        &self,
        _: skein_daemon::agent_api::client::Rect,
        _: f64,
        _: Box<dyn FnOnce(Result<skein_daemon::agent_api::client::Shot, String>) + Send>,
    ) -> Result<(), String> {
        Err("no in-process client".to_owned())
    }
}

/// Answers `daemon` requests like skeind does and everything else with
/// `answer`: `"pong"`, or the daemon's own id for a daemon started by name,
/// so a test can tell who served a request.
struct FakeLink {
    answer: String,
    stops: Arc<AtomicUsize>,
    /// Counts a `Stop` but never answers it: the reply is lost.
    hang_stop: Arc<AtomicBool>,
}

impl DaemonLink for FakeLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        if matches!(request, Request::Daemon(DaemonRequest::Stop))
            && self.hang_stop.load(Ordering::SeqCst)
        {
            self.stops.fetch_add(1, Ordering::SeqCst);
            return Box::pin(std::future::pending());
        }
        let response = self.request_now(request, stream);
        Box::pin(async move { response })
    }

    fn request_now(&self, request: Request, _: Option<ClientStream>) -> Response {
        match request {
            Request::Daemon(DaemonRequest::Stop) => {
                self.stops.fetch_add(1, Ordering::SeqCst);
                Ok(Reply::Json(json!({"pid": 4242, "running": []})))
            }
            Request::Daemon(DaemonRequest::Status) => {
                Ok(Reply::Json(json!({"pid": 4242, "running": []})))
            }
            _ => Ok(Reply::Json(json!(self.answer))),
        }
    }
}

/// One running fake daemon; ends with `kill` or on drop.
pub(super) struct FakeDaemon {
    pub(super) stops: Arc<AtomicUsize>,
    pub(super) hang_stop: Arc<AtomicBool>,
    events: Arc<SeqEventSink>,
    router: Arc<ClientRouter>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl FakeDaemon {
    pub(super) fn start(endpoint: &Endpoint, build: &str) -> Self {
        Self::start_with(endpoint, build, DAEMON_ID, "pong")
    }

    /// A daemon that answers its requests with its own id.
    pub(super) fn start_named(endpoint: &Endpoint, build: &str, daemon_id: &str) -> Self {
        Self::start_with(endpoint, build, daemon_id, daemon_id)
    }

    fn start_with(endpoint: &Endpoint, build: &str, daemon_id: &str, answer: &str) -> Self {
        let stops = Arc::new(AtomicUsize::new(0));
        let hang_stop = Arc::new(AtomicBool::new(false));
        let link: Arc<dyn DaemonLink> = Arc::new(FakeLink {
            answer: answer.to_owned(),
            stops: Arc::clone(&stops),
            hang_stop: Arc::clone(&hang_stop),
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let guard = runtime.enter();
        let events = SeqEventSink::new(Arc::new(NoEvents));
        let router = Arc::new(ClientRouter::new(
            Arc::new(NoLocalClient),
            Arc::new(NoLocalClient),
        ));
        let server = SocketServer::bind(
            endpoint,
            link,
            HelloInfo {
                build: build.to_owned(),
                daemon_id: daemon_id.to_owned(),
                host_name: format!("host-of-{daemon_id}"),
            },
            Arc::clone(&events),
        )
        .unwrap()
        .with_clients(Arc::clone(&router));
        runtime.spawn(server.serve());
        drop(guard);
        Self {
            stops,
            hang_stop,
            events,
            router,
            runtime: Some(runtime),
        }
    }

    /// Broadcasts any event to the subscribers, as skeind does.
    pub(super) fn emit(&self, event: &str, payload: &serde_json::Value) {
        self.events.emit_json(event, payload.to_string()).unwrap();
    }

    /// Calls every connected client that can answer `kind` (a `files.dirty`
    /// agent call) and waits for the first answer, on the daemon's runtime.
    pub(super) fn ask(
        &self,
        kind: &str,
        args: &serde_json::Value,
    ) -> tokio::task::JoinHandle<Result<serde_json::Value, String>> {
        let legs =
            self.router
                .peer_legs(Capability::FilesDirty, kind, args, Duration::from_secs(5));
        self.runtime
            .as_ref()
            .expect("the fake daemon is running")
            .spawn(first_success(legs))
    }

    /// Broadcasts `skein://daemon-stopping` to the subscribers, as skeind
    /// does just before it closes their connections.
    pub(super) fn announce_stopping(&self, reason: &str) {
        let payload = json!({ "reason": reason }).to_string();
        self.events
            .emit_json(DAEMON_STOPPING_EVENT, payload)
            .unwrap();
    }

    pub(super) fn kill(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Drop for FakeDaemon {
    fn drop(&mut self) {
        self.kill();
    }
}

type Slot = Arc<Mutex<Option<FakeDaemon>>>;

/// Counts starts and, when asked to start the daemon, brings one up.
struct TestLauncher {
    daemons: AtomicUsize,
    trays: AtomicUsize,
    endpoint: Endpoint,
    slot: Slot,
    /// Kills the running daemon inside the next `start_tray`, i.e. while the
    /// connection is being adopted, and waits for the close to be seen.
    kill_in_tray: AtomicBool,
    /// What a started daemon reports as its build; `None` = does not start.
    starts_with: Mutex<Option<String>>,
}

impl Launcher for TestLauncher {
    fn start_daemon(&self) -> Result<ChildWatch, String> {
        self.daemons.fetch_add(1, Ordering::SeqCst);
        if let Some(build) = self.starts_with.lock().clone() {
            *self.slot.lock() = Some(FakeDaemon::start(&self.endpoint, &build));
        }
        Ok(ChildWatch::default())
    }

    fn start_tray(&self) -> Result<(), String> {
        self.trays.fetch_add(1, Ordering::SeqCst);
        if self.kill_in_tray.swap(false, Ordering::SeqCst) {
            if let Some(mut d) = self.slot.lock().take() {
                d.kill();
            }
            // Blocking on purpose: adopt is not finished until this returns.
            std::thread::sleep(Duration::from_millis(150));
        }
        Ok(())
    }
}

/// Stands in for ending the daemon by pid: counts calls and, when `verified`,
/// "kills" the fake daemon. Touches no real process.
pub(super) struct TestProcess {
    pub(super) verified: AtomicBool,
    pub(super) ended: AtomicUsize,
    slot: Slot,
}

impl DaemonProcess for TestProcess {
    fn end_daemon(&self) -> Result<(), String> {
        if !self.verified.load(Ordering::SeqCst) {
            return Err("not verified".to_owned());
        }
        self.ended.fetch_add(1, Ordering::SeqCst);
        if let Some(mut d) = self.slot.lock().take() {
            d.kill();
        }
        Ok(())
    }
}

pub(super) struct Rig {
    pub(super) process: Arc<TestProcess>,
    pub(super) sup: Supervisor,
    pub(super) link: Arc<crate::daemon_conn::swap_link::SwapLink>,
    pub(super) states: Arc<Mutex<Vec<DaemonState>>>,
    /// The same emissions with the daemon they are about.
    pub(super) state_events: Arc<Mutex<Vec<DaemonStateEvent>>>,
    pub(super) slot: Slot,
    /// How many connections handed their daemon-to-client calls to the app.
    pub(super) served: Arc<AtomicUsize>,
    /// How many of those call streams have ended again.
    pub(super) served_ended: Arc<AtomicUsize>,
    launcher: Arc<TestLauncher>,
    endpoint: Endpoint,
    _keep: Box<dyn std::any::Any + Send>,
}

impl Rig {
    /// Nothing running yet; the launcher starts a daemon of `APP_BUILD`.
    pub(super) fn new() -> Self {
        Self::build(Some(APP_BUILD), Duration::from_secs(5), vec![20, 40])
    }

    /// The launcher "succeeds" but starts nothing, so the wait runs out.
    pub(super) fn unstartable(start_timeout: Duration) -> Self {
        Self::build(None, start_timeout, vec![20, 40])
    }

    /// A daemon running, a launcher that cannot start another, and these
    /// reconnect waits (ms): a dropped connection stays `failed` a while.
    pub(super) fn running_unstartable(start_timeout: Duration, backoff_ms: Vec<u64>) -> Self {
        let rig = Self::build(None, start_timeout, backoff_ms);
        rig.bring_daemon_up();
        rig
    }

    /// A supervisor for a remote daemon configured as `daemon_id`; the
    /// launcher would start a daemon, which a remote one must never ask for.
    pub(super) fn remote(daemon_id: &str) -> Self {
        Self::remote_with(daemon_id, Hooks::default())
    }

    /// [`Rig::remote`] with the app's event and call seams replaced.
    pub(super) fn remote_with(daemon_id: &str, hooks: Hooks) -> Self {
        let kind = DaemonKind::Remote {
            daemon_id: daemon_id.to_owned(),
        };
        Self::build_full(
            kind,
            Some(APP_BUILD),
            Duration::from_secs(5),
            vec![20, 40],
            hooks,
        )
    }

    /// [`Rig::new`] with the app's event and call seams replaced.
    pub(super) fn local_with(hooks: Hooks) -> Self {
        Self::build_full(
            DaemonKind::Local,
            Some(APP_BUILD),
            Duration::from_secs(5),
            vec![20, 40],
            hooks,
        )
    }

    /// Starts a fresh fake daemon of `APP_BUILD` answering as `daemon_id`.
    pub(super) fn bring_daemon_up_named(&self, daemon_id: &str) {
        self.bring_daemon_up_named_as(APP_BUILD, daemon_id);
    }

    /// [`Rig::bring_daemon_up_named`] reporting `build`.
    pub(super) fn bring_daemon_up_named_as(&self, build: &str, daemon_id: &str) {
        *self.slot.lock() = Some(FakeDaemon::start_named(&self.endpoint, build, daemon_id));
    }

    /// Emits an event from the running fake daemon.
    pub(super) fn daemon_emit(&self, event: &str, payload: &serde_json::Value) {
        self.slot
            .lock()
            .as_ref()
            .expect("a daemon is running")
            .emit(event, payload);
    }

    /// Has the running fake daemon call its connected client.
    pub(super) fn daemon_ask(
        &self,
        kind: &str,
        args: &serde_json::Value,
    ) -> tokio::task::JoinHandle<Result<serde_json::Value, String>> {
        self.slot
            .lock()
            .as_ref()
            .expect("a daemon is running")
            .ask(kind, args)
    }

    /// Starts a fresh fake daemon of `APP_BUILD` at the endpoint.
    pub(super) fn bring_daemon_up(&self) {
        self.bring_daemon_up_as(APP_BUILD);
    }

    /// Starts a fresh fake daemon reporting `build` (its daemon id is
    /// [`DAEMON_ID`]).
    pub(super) fn bring_daemon_up_as(&self, build: &str) {
        *self.slot.lock() = Some(FakeDaemon::start(&self.endpoint, build));
    }

    fn build(starts_with: Option<&str>, start_timeout: Duration, backoff_ms: Vec<u64>) -> Self {
        Self::build_kind(DaemonKind::Local, starts_with, start_timeout, backoff_ms)
    }

    fn build_kind(
        kind: DaemonKind,
        starts_with: Option<&str>,
        start_timeout: Duration,
        backoff_ms: Vec<u64>,
    ) -> Self {
        Self::build_full(
            kind,
            starts_with,
            start_timeout,
            backoff_ms,
            Hooks::default(),
        )
    }

    fn build_full(
        kind: DaemonKind,
        starts_with: Option<&str>,
        start_timeout: Duration,
        backoff_ms: Vec<u64>,
        hooks: Hooks,
    ) -> Self {
        let (endpoint, keep) = new_endpoint();
        let slot: Slot = Arc::new(Mutex::new(None));
        let launcher = Arc::new(TestLauncher {
            daemons: AtomicUsize::new(0),
            trays: AtomicUsize::new(0),
            endpoint: endpoint.clone(),
            slot: Arc::clone(&slot),
            kill_in_tray: AtomicBool::new(false),
            starts_with: Mutex::new(starts_with.map(str::to_owned)),
        });
        let states = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&states);
        let state_events = Arc::new(Mutex::new(Vec::new()));
        let event_log = Arc::clone(&state_events);
        let process = Arc::new(TestProcess {
            verified: AtomicBool::new(true),
            ended: AtomicUsize::new(0),
            slot: Arc::clone(&slot),
        });
        let served = Arc::new(AtomicUsize::new(0));
        let served_ended = Arc::new(AtomicUsize::new(0));
        let (started, ended) = (Arc::clone(&served), Arc::clone(&served_ended));
        let seams = Seams {
            launcher: Arc::clone(&launcher) as Arc<dyn Launcher>,
            process: Arc::clone(&process) as Arc<dyn DaemonProcess>,
            emit: Arc::new(move |s| {
                log.lock().push(s.state.clone());
                event_log.lock().push(s.clone());
            }),
            events: hooks.events,
            serve_calls: hooks.serve_calls.unwrap_or_else(|| {
                Arc::new(move |_daemon, mut receiver| {
                    started.fetch_add(1, Ordering::SeqCst);
                    let ended = Arc::clone(&ended);
                    tokio::spawn(async move {
                        while receiver.recv().await.is_some() {}
                        ended.fetch_add(1, Ordering::SeqCst);
                    });
                })
            }),
        };
        let timings = Timings {
            poll_every: Duration::from_millis(10),
            start_timeout,
            backoff: backoff_ms
                .iter()
                .copied()
                .map(Duration::from_millis)
                .collect(),
            remote_backoff: backoff_ms.into_iter().map(Duration::from_millis).collect(),
            stop_timeout: Duration::from_secs(5),
        };
        let config = Config {
            kind,
            endpoint: endpoint.clone(),
            app_build: APP_BUILD.to_owned(),
            timings,
        };
        let (sup, link) = Supervisor::new(
            config,
            tokio::runtime::Handle::current(),
            seams,
            Arc::default(),
        );
        Self {
            process,
            sup,
            link,
            states,
            state_events,
            slot,
            served,
            served_ended,
            launcher,
            endpoint,
            _keep: Box::new(keep),
        }
    }

    /// A daemon already running before the app connects.
    pub(super) fn running(build: &str) -> Self {
        let rig = Self::new();
        *rig.slot.lock() = Some(FakeDaemon::start(&rig.endpoint, build));
        rig
    }

    pub(super) fn daemon_starts(&self) -> usize {
        self.launcher.daemons.load(Ordering::SeqCst)
    }

    pub(super) fn tray_starts(&self) -> usize {
        self.launcher.trays.load(Ordering::SeqCst)
    }

    /// The next adopted connection loses its daemon before it is `connected`.
    pub(super) fn kill_daemon_during_next_adopt(&self) {
        self.launcher.kill_in_tray.store(true, Ordering::SeqCst);
    }

    /// The running daemon announces its stop, gives the event time to be
    /// written out, then ends.
    pub(super) async fn announce_and_kill_daemon(&self, reason: &str) {
        if let Some(d) = self.slot.lock().as_ref() {
            d.announce_stopping(reason);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        self.kill_daemon();
    }

    pub(super) fn kill_daemon(&self) {
        if let Some(mut d) = self.slot.lock().take() {
            d.kill();
        }
    }

    pub(super) fn recorded(&self) -> Vec<DaemonState> {
        self.states.lock().clone()
    }

    pub(super) async fn wait_state(&self, what: &str, cond: impl Fn(&DaemonState) -> bool) {
        let sup = self.sup.clone();
        wait_until(what, move || cond(&sup.state())).await;
    }
}
