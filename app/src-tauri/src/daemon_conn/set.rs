//! The daemons this app is connected to, by daemon id (#985).
//!
//! One [`Supervisor`] per daemon, each with its own link, state, event
//! subscription and reconnect. The local daemon is always there; remote ones
//! are added by id. A command names its daemon by id, or none for the local
//! one.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::RwLock;
use skein_daemon::transport::DaemonLink;

use super::Supervisor;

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
        let inner = Arc::new(Inner {
            local,
            remotes: RwLock::new(HashMap::new()),
        });
        // When the local daemon says who it is, a remote of that id is the
        // local daemon reached by its network address: refuse it.
        let weak: Weak<Inner> = Arc::downgrade(&inner);
        inner.local.set_identified_hook(Arc::new(move |id: &str| {
            let Some(inner) = weak.upgrade() else { return };
            let found: Vec<Supervisor> = inner
                .remotes
                .read()
                .values()
                .filter(|s| s.daemon_id().as_deref() == Some(id))
                .cloned()
                .collect();
            for supervisor in found {
                supervisor.refuse_collision();
            }
        }));
        Self(inner)
    }

    /// The remote daemon configured as `daemon_id`, never the local one (even
    /// when the local daemon answered with that id).
    pub(crate) fn remote(&self, daemon_id: &str) -> Option<Supervisor> {
        self.0.remotes.read().get(daemon_id).cloned()
    }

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

    /// Adds a remote daemon. An entry of the same id is shut down first (its
    /// last event is `stopped`, then the new one's own states follow) and
    /// replaced; returns whether there was one.
    pub(crate) fn add_remote(&self, daemon_id: String, supervisor: Supervisor) -> bool {
        let local = self.0.local.clone();
        supervisor.set_local_id_source(Arc::new(move || local.daemon_id()));
        let mut remotes = self.0.remotes.write();
        let replaced = remotes.remove(&daemon_id);
        if let Some(old) = &replaced {
            old.shut_down();
        }
        remotes.insert(daemon_id, supervisor);
        replaced.is_some()
    }

    /// Removes a remote daemon and shuts its supervisor down for good: no
    /// more attempts, its connection closed, its last event `stopped` with
    /// "This host was removed." and none after it. False when there is no
    /// remote of that id (the local daemon is never removed).
    pub(crate) fn remove_remote(&self, daemon_id: &str) -> bool {
        let removed = self.0.remotes.write().remove(daemon_id);
        removed.is_some_and(|supervisor| {
            supervisor.shut_down();
            true
        })
    }
}
