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
pub(super) fn test_dispatcher(data_dir: &Path) -> Arc<Dispatcher> {
    let paths = Paths {
        data_dir: data_dir.to_path_buf(),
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
    Arc::new(Dispatcher::from_daemon(&daemon))
}
