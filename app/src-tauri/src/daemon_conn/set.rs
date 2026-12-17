//! The daemons this app is connected to, by daemon id (#985).
//!
//! One [`Supervisor`] per daemon, each with its own link, state, event
//! subscription and reconnect. The local daemon is always there; remote ones
//! are added by id. A command names its daemon by id, or none for the local
//! one.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::RwLock;
use skein_daemon::transport::DaemonLink;

use super::{DaemonStateEvent, Supervisor};

struct Inner {
    local: Supervisor,
    /// Remote daemons by the id they were configured with.
    remotes: RwLock<HashMap<String, Supervisor>>,
}

/// The managed state: cheap to clone.
#[derive(Clone)]
pub(crate) struct DaemonSet(Arc<Inner>);

impl DaemonSet {
    pub(crate) fn new(local: Supervisor) -> Self {
        Self(Arc::new(Inner {
            local,
            remotes: RwLock::new(HashMap::new()),
        }))
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "nothing outside the set asks for it yet")
    )]
    pub(crate) fn local(&self) -> &Supervisor {
        &self.0.local
    }

    /// The supervisor of `daemon`: none is the local daemon, an id is the
    /// local daemon when that is the id it answered with, else the remote
    /// entry of that id.
    ///
    /// # Errors
    /// No daemon of that id.
    pub(crate) fn resolve(&self, daemon: Option<&str>) -> Result<Supervisor, String> {
        let Some(id) = daemon else {
            return Ok(self.0.local.clone());
        };
        if self.0.local.daemon_id().as_deref() == Some(id) {
            return Ok(self.0.local.clone());
        }
        self.0
            .remotes
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| format!("unknown daemon {id}"))
    }

    /// `daemon`'s link. It keeps answering "not connected" while that daemon
    /// is down, so it can be held across reconnects.
    ///
    /// # Errors
    /// No daemon of that id.
    pub(crate) fn link(&self, daemon: Option<&str>) -> Result<Arc<dyn DaemonLink>, String> {
        let link: Arc<dyn DaemonLink> = self.resolve(daemon)?.link();
        Ok(link)
    }

    /// Adds a remote daemon, replacing an entry of the same id.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no remote daemon is configured in production yet")
    )]
    pub(crate) fn add_remote(&self, daemon_id: String, supervisor: Supervisor) {
        self.0.remotes.write().insert(daemon_id, supervisor);
    }

    /// Every daemon with its state: the local one first, the remotes by id.
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing lists the daemons yet"))]
    pub(crate) fn list(&self) -> Vec<DaemonStateEvent> {
        let entry = Supervisor::state_event;
        let remotes = self.0.remotes.read();
        let mut ids: Vec<_> = remotes.keys().collect();
        ids.sort();
        std::iter::once(entry(&self.0.local))
            .chain(ids.into_iter().filter_map(|id| remotes.get(id)).map(entry))
            .collect()
    }
}
