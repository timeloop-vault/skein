//! The "Link daemons" switch (#1110, `docs/skeind-p3b-design.md`): the part of
//! the host service that mints a peer credential on a host (B), hands it to
//! the local daemon (A) and takes both back. The peer token only passes from
//! the mint answer into `peers.link`: it is in no file, log line or error.
//!
//! The public methods take the gate; the rest run with it already held.

use skein_proto::request::PeerLink;

use super::keychain::TokenStore;
use super::model::HostEntry;
use super::pair_error::{HostError, HostErrorCode};
use super::service::{Connections, HostService, HostView, Pairer};
use crate::daemon_conn::DaemonState;

/// A daemon's answer for a link or credential it does not have.
const UNKNOWN_DAEMON: &str = "unknown_daemon";

/// The label the host gets when the local daemon gives no name.
const FALLBACK_NAME: &str = "Skein desktop";

/// Whether an unlink or revoke left nothing behind.
fn done(result: Result<(), String>) -> Result<(), String> {
    match result {
        Err(e) if e != UNKNOWN_DAEMON => Err(e),
        _ => Ok(()),
    }
}

impl<P: Pairer, C: Connections, T: TokenStore + 'static> HostService<P, C, T> {
    /// The view of `entry` as the list has it now.
    pub(super) fn current_view(&self, entry: &HostEntry) -> HostView {
        let current = self.snapshot().ok();
        let current = current.as_ref().and_then(|l| l.get(&entry.daemon_id));
        self.view(current.unwrap_or(entry))
    }

    fn is_connected(&self, daemon_id: &str) -> bool {
        matches!(
            self.conns.state(daemon_id),
            Some(DaemonState::Connected { .. })
        )
    }

    /// Turns the switch of a host on or off. On, again, links anew.
    ///
    /// # Errors
    /// `unknown_host`, `not_connected`, `local_unavailable`, `link_failed`,
    /// `store_failed`.
    pub(crate) async fn set_linked(
        &self,
        daemon_id: &str,
        linked: bool,
    ) -> Result<HostView, HostError> {
        let _gate = self.gate.lock().await;
        let entry = self
            .snapshot()?
            .get(daemon_id)
            .cloned()
            .ok_or_else(|| HostError::unknown_host(daemon_id))?;
        if linked {
            self.link_host(&entry).await?;
        } else {
            self.unlink_host(daemon_id).await?;
        }
        Ok(self.current_view(&entry))
    }

    async fn link_host(&self, entry: &HostEntry) -> Result<(), HostError> {
        let id = &entry.daemon_id;
        if !entry.enabled || !self.is_connected(id) {
            return Err(HostError::not_connected());
        }
        let own = self
            .conns
            .local_daemon_id()
            .ok_or_else(HostError::local_unavailable)?;
        let name = self.conns.own_name();
        let name = name.as_deref().map(str::trim).filter(|n| !n.is_empty());
        let minted = self
            .conns
            .mint(id, &own, name.unwrap_or(FALLBACK_NAME))
            .await
            .map_err(|e| HostError::link_failed("the host did not create a link credential", &e))?;
        // Saved before A has the token, so a credential in use is never
        // unknown here. A new mint made B revoke any earlier one.
        let saved = self
            .save_link_ids(id, |e| {
                e.peer_credential_id = Some(minted.credential_id.clone());
                e.pending_revoke = None;
            })
            .await;
        if let Err(e) = saved {
            let revoked = self.conns.revoke(id, &own, &minted.credential_id).await;
            if let Err(k) = done(revoked) {
                tracing::warn!("hosts: the unsaved credential of {id} is not revoked: {k}");
            }
            return Err(e);
        }
        let link = PeerLink {
            daemon_id: id.clone(),
            address: entry.address.clone(),
            port: entry.port,
            key_hash: entry.key_hash.clone(),
            token: minted.token,
            label: entry.name.clone(),
        };
        if let Err(e) = self.conns.link(link).await {
            let saved = self
                .save_link_ids(id, |e| {
                    e.pending_revoke = e.peer_credential_id.take();
                })
                .await;
            if let Err(k) = saved {
                tracing::warn!("hosts: the failed link of {id} is not saved: {}", k.message);
            }
            self.flush_pending(id).await;
            (self.changed)();
            return Err(HostError::link_failed(
                "this computer's daemon did not take the link",
                &e,
            ));
        }
        (self.changed)();
        tracing::info!("hosts: linked with {id}");
        Ok(())
    }

    /// Unlinks A first, so a failure there changes nothing. An unreachable B
    /// gets the revoke when it next connects.
    async fn unlink_host(&self, daemon_id: &str) -> Result<(), HostError> {
        done(self.conns.unlink(daemon_id).await)
            .map_err(|e| HostError::link_failed("the link could not be removed", &e))?;
        self.save_link_ids(daemon_id, |e| {
            if let Some(id) = e.peer_credential_id.take() {
                e.pending_revoke = Some(id);
            }
        })
        .await?;
        self.flush_pending(daemon_id).await;
        (self.changed)();
        tracing::info!("hosts: unlinked from {daemon_id}");
        Ok(())
    }

    /// Changes one entry of the list as it is now and saves it.
    async fn save_link_ids(
        &self,
        daemon_id: &str,
        change: impl FnOnce(&mut HostEntry),
    ) -> Result<(), HostError> {
        let mut list = self.snapshot()?;
        let entry = list.get_mut(daemon_id).ok_or_else(|| {
            HostError::new(
                HostErrorCode::UnknownHost,
                format!("no paired host has the id {daemon_id}"),
            )
        })?;
        change(entry);
        self.commit(list).await
    }

    /// Sends a revoke that is still owed to a host, when both sides can take
    /// part. Kept for next time on any failure.
    pub(super) async fn flush_pending(&self, daemon_id: &str) {
        let Ok(list) = self.snapshot() else { return };
        let Some(credential) = list.get(daemon_id).and_then(|e| e.pending_revoke.clone()) else {
            return;
        };
        if !self.is_connected(daemon_id) {
            return;
        }
        let Some(own) = self.conns.local_daemon_id() else {
            return;
        };
        if let Err(e) = done(self.conns.revoke(daemon_id, &own, &credential).await) {
            tracing::warn!("hosts: the revoke on {daemon_id} is still pending: {e}");
            return;
        }
        match self
            .save_link_ids(daemon_id, |e| e.pending_revoke = None)
            .await
        {
            Ok(()) => (self.changed)(),
            Err(e) => tracing::warn!(
                "hosts: the revoke on {daemon_id} is not saved: {}",
                e.message
            ),
        }
    }

    /// A host's connection came up.
    pub(crate) async fn on_host_connected(&self, daemon_id: &str) {
        let _gate = self.gate.lock().await;
        self.flush_pending(daemon_id).await;
    }

    /// The local daemon's connection came up: it is told which links are
    /// paused (D8), and revokes that waited for its id are sent.
    pub(crate) async fn on_local_connected(&self) {
        let _gate = self.gate.lock().await;
        if self.conns.local_daemon_id().is_none() {
            return;
        }
        let Ok(list) = self.snapshot() else { return };
        for entry in list.iter() {
            self.send_enabled(&entry.daemon_id, entry.enabled).await;
            self.flush_pending(&entry.daemon_id).await;
        }
    }

    /// Never fails: it is sent again on the next local connect.
    pub(super) async fn send_enabled(&self, daemon_id: &str, enabled: bool) {
        if let Err(e) = done(self.conns.set_enabled(daemon_id, enabled).await) {
            tracing::warn!("hosts: the link of {daemon_id} did not get enabled={enabled}: {e}");
        }
    }

    /// A re-pair drops the link (D7), and the credential of a dropped link is
    /// owed a revoke at once: the rest of the pairing can still fail. Only
    /// warns: the pairing code is spent.
    pub(super) async fn unlink_replaced(&self, daemon_id: &str) {
        if let Err(e) = done(self.conns.unlink(daemon_id).await) {
            tracing::warn!("hosts: the old link of {daemon_id} is not removed: {e}");
            return;
        }
        let linked = self.snapshot().is_ok_and(|l| {
            l.get(daemon_id)
                .is_some_and(|e| e.peer_credential_id.is_some())
        });
        if !linked {
            return;
        }
        let saved = self
            .save_link_ids(daemon_id, |e| {
                e.pending_revoke = e.peer_credential_id.take();
            })
            .await;
        match saved {
            Ok(()) => (self.changed)(),
            Err(e) => tracing::warn!(
                "hosts: the dropped link of {daemon_id} is not saved: {}",
                e.message
            ),
        }
    }

    /// Takes both sides of the link back while the connection still exists. A
    /// host that cannot be reached keeps its credential, which is not an error.
    ///
    /// # Errors
    /// `link_failed` when the local daemon did not confirm that it has no link.
    /// It may hold one this list does not know of, which nothing would list
    /// once the host is gone.
    pub(super) async fn unlink_before_remove(&self, entry: &HostEntry) -> Result<(), HostError> {
        let id = &entry.daemon_id;
        done(self.conns.unlink(id).await).map_err(|e| {
            HostError::link_failed(
                "the host was not removed, because its link could not be removed; try again \
                 when this computer's Skein daemon is running",
                &e,
            )
        })?;
        let credential = entry
            .peer_credential_id
            .as_ref()
            .or(entry.pending_revoke.as_ref());
        if let Some(credential) = credential
            && self.is_connected(id)
            && let Some(own) = self.conns.local_daemon_id()
            && let Err(e) = done(self.conns.revoke(id, &own, credential).await)
        {
            tracing::warn!("hosts: the credential on {id} is not revoked: {e}");
        }
        Ok(())
    }
}
