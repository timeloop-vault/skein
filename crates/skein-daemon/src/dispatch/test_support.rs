//! The one way the dispatch tests build a [`Dispatcher`], so a new handle
//! is added in one place.

use std::path::Path;
use std::sync::Arc;

use super::Dispatcher;
use crate::agent_api::client::{ClientRequests, Rect, Shot, WebviewCapture};
use crate::agent_api::state::AgentRequest;
use crate::boot_resume::BootResume;
use crate::daemon::{Daemon, Probe, spawn_env, test_runtime};
use crate::db::Database;
use crate::design::PreviewState;
use crate::event_sink::{EventSink, SharedEventSink};
use crate::harness_config::HarnessConfig;
use crate::paths::Paths;
use crate::room_store::RoomStore;
use crate::spawn_env::state::SpawnEnvState;
use crate::spawn_settings::SpawnSettings;
use crate::transport::InProcessTransport;
use crate::watcher::WatcherManager;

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

/// A dispatcher over `db`, default settings kept under `data_dir`, a detached
/// boot preparation, an unavailable harness-config bundle ("test") and a
/// fresh watcher table.
///
/// The runner, phase service, delivery handle and event seq sink come from a
/// whole daemon built the way the app builds one (as `harness_runner/tests`
/// does), over its own database under `data_dir/daemon`: there is no cheaper
/// way to make a `HarnessRunner`. They are therefore NOT over `db`; a test
/// that needs the runner to see its rooms must seed this daemon's store.
pub(super) fn test_dispatcher(db: Database, data_dir: &Path) -> Dispatcher {
    let paths = Paths {
        data_dir: data_dir.join("daemon"),
        resource_dir: Err("no bundle in tests".to_owned()),
    };
    let daemon_env = Arc::new(spawn_env(&paths, Probe::Skip).unwrap());
    let client = Arc::new(NoClient);
    let daemon = Daemon::build(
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
    .unwrap();
    // The room store is never loaded, so the runner's worker starts nothing.
    let db = Arc::new(db);
    let events: SharedEventSink = Arc::new(NoopSink);
    let rooms = RoomStore::new(Arc::clone(&db), Arc::clone(&events));
    let preview = Arc::new(PreviewState::new(Arc::clone(&db)));
    let spawn_env = Arc::new(SpawnEnvState {
        data_dir: data_dir.to_path_buf(),
        settings: parking_lot::RwLock::new(SpawnSettings::default()),
        degraded: parking_lot::RwLock::new(None),
    });
    Dispatcher {
        db,
        rooms,
        boot_resume: Arc::new(BootResume::detached()),
        watcher: WatcherManager::new(),
        spawn_env,
        harness_config: HarnessConfig::unavailable("test"),
        events,
        preview,
        harness_runner: Arc::clone(&daemon.harness_runner),
        phase: Arc::clone(&daemon.phase),
        delivery: daemon.delivery.clone(),
        event_seq: Arc::clone(&daemon.event_seq),
    }
}
