//! A restartable fake skeind, a recording launcher and the rig around them.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::event_seq::SeqEventSink;
use skein_daemon::event_sink::EventSink;
use skein_daemon::lifecycle::DAEMON_STOPPING_EVENT;
use skein_daemon::transport::{DaemonLink, HelloInfo, SocketServer};
use skein_proto::request::DaemonRequest;
use skein_proto::wire::Endpoint;
use skein_proto::{Reply, Request, Response};

use crate::daemon_conn::{
    ChildWatch, DaemonProcess, DaemonState, Launcher, Seams, Supervisor, Timings,
};
use crate::socket_test_support::{NoEvents, wait_until};

/// The build string the supervisor under test expects.
pub(super) const APP_BUILD: &str = "app-build";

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

/// Answers `daemon` requests like skeind does and everything else `"pong"`.
struct FakeLink {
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
            _ => Ok(Reply::Json(json!("pong"))),
        }
    }
}

/// One running fake daemon; ends with `kill` or on drop.
pub(super) struct FakeDaemon {
    pub(super) stops: Arc<AtomicUsize>,
    pub(super) hang_stop: Arc<AtomicBool>,
    events: Arc<SeqEventSink>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl FakeDaemon {
    pub(super) fn start(endpoint: &Endpoint, build: &str) -> Self {
        let stops = Arc::new(AtomicUsize::new(0));
        let hang_stop = Arc::new(AtomicBool::new(false));
        let link: Arc<dyn DaemonLink> = Arc::new(FakeLink {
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
        let server = SocketServer::bind(
            endpoint,
            link,
            HelloInfo {
                build: build.to_owned(),
                daemon_id: "test-daemon".to_owned(),
                host_name: "test-host".to_owned(),
            },
            Arc::clone(&events),
        )
        .unwrap();
        runtime.spawn(server.serve());
        drop(guard);
        Self {
            stops,
            hang_stop,
            events,
            runtime: Some(runtime),
        }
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

    /// Starts a fresh fake daemon of `APP_BUILD` at the endpoint.
    pub(super) fn bring_daemon_up(&self) {
        *self.slot.lock() = Some(FakeDaemon::start(&self.endpoint, APP_BUILD));
    }

    fn build(starts_with: Option<&str>, start_timeout: Duration, backoff_ms: Vec<u64>) -> Self {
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
            emit: Arc::new(move |s| log.lock().push(s.clone())),
            events: Arc::new(NoEvents),
            serve_calls: Arc::new(move |mut receiver| {
                started.fetch_add(1, Ordering::SeqCst);
                let ended = Arc::clone(&ended);
                tokio::spawn(async move {
                    while receiver.recv().await.is_some() {}
                    ended.fetch_add(1, Ordering::SeqCst);
                });
            }),
        };
        let timings = Timings {
            poll_every: Duration::from_millis(10),
            start_timeout,
            backoff: backoff_ms.into_iter().map(Duration::from_millis).collect(),
            stop_timeout: Duration::from_secs(5),
        };
        let (sup, link) = Supervisor::new(
            endpoint.clone(),
            APP_BUILD.to_owned(),
            tokio::runtime::Handle::current(),
            seams,
            timings,
        );
        Self {
            process,
            sup,
            link,
            states,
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
