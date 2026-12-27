//! Who this daemon is linked with, in either direction, and the locally
//! stored name of each. The names were cleaned when they were stored.

use std::sync::Arc;

use crate::db::{PeerCredentialRow, PeerStatus};
use crate::devices::Devices;
use crate::peer_link::PeerLinks;
use crate::review::now_ms;

#[cfg(test)]
mod tests;

/// The linked peers: the dialed links and the accepted credentials. Daemon
/// ids are taken in canonical form. Cheap to clone.
#[derive(Clone)]
pub struct PeerDirectory {
    links: Arc<PeerLinks>,
    devices: Devices,
}

impl PeerDirectory {
    #[must_use]
    pub fn new(links: Arc<PeerLinks>, devices: Devices) -> Self {
        Self { links, devices }
    }

    /// Whether this daemon dials `daemon_id` (in any state, also paused,
    /// refused or offline) or has an active credential for it.
    ///
    /// # Errors
    /// The db's message. Also when neither is found but the peer files could
    /// not all be read, so a link may be missing: queued mail is then kept.
    pub fn is_linked(&self, daemon_id: &str) -> Result<bool, String> {
        let linked = self.links.has_link(daemon_id)
            || self
                .credentials(daemon_id)?
                .iter()
                .any(|(_, status)| *status == PeerStatus::Active);
        if !linked && self.links.load_incomplete() {
            return Err("the stored links could not all be read".to_owned());
        }
        Ok(linked)
    }

    /// `(daemon_id, label)` of every linked daemon, each once: the dialed
    /// ones (in any state) by daemon id, then those only accepted, in the
    /// order of `list_peers`. Never this daemon.
    ///
    /// # Errors
    /// The db's message.
    pub fn linked(&self) -> Result<Vec<(String, String)>, String> {
        let active: Vec<PeerCredentialRow> = self
            .devices
            .list_peers(now_ms())?
            .into_iter()
            .filter(|(_, status)| *status == PeerStatus::Active)
            .map(|(row, _)| row)
            .collect();
        let mut linked: Vec<(String, String)> = Vec::new();
        for entry in self.links.entries() {
            let label = self.links.label(&entry.daemon_id).unwrap_or(entry.label);
            linked.push((entry.daemon_id, label));
        }
        for row in active {
            if linked.iter().all(|(id, _)| *id != row.peer_daemon_id) {
                linked.push((row.peer_daemon_id, row.name));
            }
        }
        linked.retain(|(id, _)| id != self.links.own_id());
        Ok(linked)
    }

    /// The dialed link's label, else the active credential's name, else the
    /// newest inactive one's; `None` when the daemon was never known.
    ///
    /// # Errors
    /// The db's message.
    pub fn label(&self, daemon_id: &str) -> Result<Option<String>, String> {
        if let Some(label) = self.links.label(daemon_id) {
            return Ok(Some(label));
        }
        let rows = self.credentials(daemon_id)?;
        let row = rows
            .iter()
            .find(|(_, status)| *status == PeerStatus::Active)
            .or_else(|| rows.last());
        Ok(row.map(|(row, _)| row.name.clone()))
    }

    /// [`Self::label`] for showing: a failed lookup is logged and reads as
    /// unknown.
    #[must_use]
    pub fn host_name(&self, daemon_id: &str) -> Option<String> {
        self.label(daemon_id).unwrap_or_else(|error| {
            tracing::warn!(%error, "peer mail: label lookup failed");
            None
        })
    }

    /// How the unread badge names the sender of mail from `daemon_id`: the
    /// stored name of the machine. Never for text pasted into a harness.
    #[must_use]
    pub fn badge_name(&self, daemon_id: &str) -> String {
        match self.host_name(daemon_id) {
            Some(label) => format!("{label} (another machine)"),
            None => "another machine".to_owned(),
        }
    }

    /// The credentials of `daemon_id`, in the order of `list_peers`.
    fn credentials(&self, daemon_id: &str) -> Result<Vec<(PeerCredentialRow, PeerStatus)>, String> {
        let mut rows = self.devices.list_peers(now_ms())?;
        rows.retain(|(row, _)| row.peer_daemon_id == daemon_id);
        Ok(rows)
    }
}
