//! The one way the dispatch tests build a [`Dispatcher`], so a new handle
//! is added in one place.

use std::path::Path;
use std::sync::Arc;

use super::Dispatcher;
use crate::agent_api::client::{ClientRequests, Rect, Shot, WebviewCapture};
use crate::agent_api::state::AgentRequest;
use crate::daemon::{Daemon, Probe, spawn_env, test_runtime};
use crate::event_sink::EventSink;
use crate::paths::Paths;
use crate::transport::InProcessTransport;
use crate::workspaces::Workspaces;

/// Swallows every event.
pub(super) struct NoopSink;

impl EventSink for NoopSink {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

/// The client seams of a daemon with no client attached.
struct NoClient;

impl ClientRequests for NoClient {
    fn send(&self, _request: &AgentRequest) -> Result<(), String> {
        Err("no client".to_owned())
    }
}

impl WebviewCapture for NoClient {
    fn capture(
        &self,
        _rect: Rect,
        _scale: f64,
        _done: Box<dyn FnOnce(Result<Shot, String>) + Send>,
    ) -> Result<(), String> {
        Err("no client".to_owned())
    }
}

/// A dispatcher over a whole daemon built the way the app builds one (as
/// `harness_runner/tests` does), with its database (`skein.db`) and default
/// settings under `data_dir`, no harness-config bundle and no client. Every
/// handle comes from that one daemon, so a test seeds `d.db` (or `d.rooms`)
/// and the runner, phase service and the rest see the same data. The room
/// store is never loaded, so the runner's worker starts nothing.
pub(crate) fn test_dispatcher(data_dir: &Path) -> Arc<Dispatcher> {
    test_dispatcher_listening(data_dir, true)
}

/// [`test_dispatcher`] for a daemon that does (`true`, a made-up bound
/// address) or does not (`false`) run the network listener (#978).
pub(crate) fn test_dispatcher_listening(data_dir: &Path, listening: bool) -> Arc<Dispatcher> {
    test_dispatcher_with(data_dir, listening, Workspaces::none())
}

/// [`test_dispatcher`] with the workspace root `root` (#981, #982); it must
/// exist.
pub(crate) fn test_dispatcher_with_root(data_dir: &Path, root: &Path) -> Arc<Dispatcher> {
    let workspaces = Workspaces::configure(root).unwrap();
    test_dispatcher_with(data_dir, true, workspaces)
}

fn test_dispatcher_with(
    data_dir: &Path,
    listening: bool,
    workspaces: Workspaces,
) -> Arc<Dispatcher> {
    let daemon = test_daemon(data_dir).with_workspaces(workspaces);
    daemon
        .accept
        .fake_listening(listening.then(|| std::net::SocketAddr::from(([127, 0, 0, 1], 7443))));
    Arc::new(Dispatcher::from_daemon(&daemon))
}

/// The daemon [`test_dispatcher`] is built over, for a test that needs the
/// daemon itself.
pub(crate) fn test_daemon(data_dir: &Path) -> Daemon {
    let paths = Paths {
        data_dir: data_dir.to_path_buf(),
        resource_dir: Err("no bundle in tests".to_owned()),
    };
    let daemon_env = Arc::new(spawn_env(&paths, Probe::Skip).unwrap());
    let client = Arc::new(NoClient);
    Daemon::build(
        &paths,
        daemon_env,
        "skein.test".to_owned(),
        None,
        InProcessTransport {
            events: Arc::new(NoopSink),
            client: client.clone(),
            capture: client,
        },
        test_runtime(),
    )
    .unwrap()
}

/// A multi-thread runtime whose blocking pool has one thread, for tests that
/// need a `spawn_blocking` handler to still be pending after one poll.
pub(crate) fn one_blocking_slot_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

/// Holds the only blocking-pool thread of a [`one_blocking_slot_runtime`]
/// until released or dropped. The pool is FIFO, so a handler's own
/// `spawn_blocking` cannot start meanwhile and its first poll is `Pending`
/// every time; without this a fast pool thread can finish the job before
/// that poll (#919). Release it before awaiting anything that needs the pool.
pub(crate) struct BlockingPoolHeld(Option<std::sync::mpsc::Sender<()>>);

impl BlockingPoolHeld {
    /// Must be called inside the runtime (`rt.block_on`).
    pub(crate) fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        drop(tokio::task::spawn_blocking(move || {
            let _ = rx.recv();
        }));
        Self(Some(tx))
    }

    pub(crate) fn release(&mut self) {
        self.0.take();
    }
}
