//! The one way the dispatch tests build a [`Dispatcher`], so a new handle
//! is added in one place.

use std::path::Path;
use std::sync::Arc;

use super::Dispatcher;
use crate::boot_resume::BootResume;
use crate::db::Database;
use crate::design::PreviewState;
use crate::event_sink::{EventSink, SharedEventSink};
use crate::harness_config::HarnessConfig;
use crate::room_store::RoomStore;
use crate::spawn_env::state::SpawnEnvState;
use crate::spawn_settings::SpawnSettings;
use crate::watcher::WatcherManager;

/// Swallows every event.
pub(super) struct NoopSink;

impl EventSink for NoopSink {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

/// A dispatcher over `db`, default settings kept under `data_dir`, a detached
/// boot preparation, an unavailable harness-config bundle ("test") and a
/// fresh watcher table.
pub(super) fn test_dispatcher(db: Database, data_dir: &Path) -> Dispatcher {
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
    }
}
