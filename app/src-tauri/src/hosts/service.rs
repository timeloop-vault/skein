//! The host service (#987): pairing, enabling, removing and retrying remote
//! hosts, and connecting the enabled ones at startup. It owns the host list
//! and talks to the three things outside it through seams (pairing over the
//! network, the connections of the daemon set, the OS keychain), so it runs
//! in tests with no Tauri, no network and no real keychain.
//!
//! The device token is a secret. It travels from the pair answer into the
//! keychain and from the keychain into a connection's endpoint, and is in no
//! error message, log line, event or file: `hosts.json` has no field for it.
//!
//! No sync lock is held across an await: each lock is taken for one read or
//! one swap. Every command that changes anything (pair, enable, remove, a
//! retry that starts a host, the startup connect) holds one async mutex for
//! its whole run, so two of them never interleave, and a command that awaited
//! the network reads the list again afterwards instead of using an older copy.
//! The keychain and the file are blocking APIs: they run on the blocking pool,
//! never on the main thread or an async worker.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use skein_client::{PairError, PairResponse};
use tokio::task::JoinSet;

use super::keychain::{KeychainError, TokenStore};
use super::model::{HostEntry, HostList, validate_address, validate_port};
use super::pair_error::{HostError, HostErrorCode, from_pair_error};
use super::peers::Peers;
use super::store::{self, StoreError};
use crate::daemon_conn::{DaemonState, RefusedReason};

/// Pairs this device with a host over the network.
pub(crate) trait Pairer: Send + Sync {
    fn pair(
        &self,
        addr: &str,
        key_hash: &str,
        code: &str,
        device_name: Option<&str>,
    ) -> impl Future<Output = Result<PairResponse, PairError>> + Send;
}

/// The remote part of the daemon set, and the link requests sent over it.
pub(crate) trait Connections: Peers {
    /// The local daemon's id, once its hello has been answered.
    fn local_daemon_id(&self) -> Option<String>;
    /// Adds a supervisor for `entry` with `token` (replacing one of the same
    /// id) and runs its first connect attempt.
    fn connect(&self, entry: &HostEntry, token: &str) -> impl Future<Output = DaemonState> + Send;
    /// A new attempt on an existing supervisor; false when there is none.
    fn retry(&self, daemon_id: &str) -> impl Future<Output = bool> + Send;
    /// Shuts the supervisor down and drops it; false when there was none.
    fn remove(&self, daemon_id: &str) -> bool;
    /// The state of the supervisor, if there is one.
    fn state(&self, daemon_id: &str) -> Option<DaemonState>;
}

/// One host as the webview sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostView {
    pub(crate) daemon_id: String,
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) port: u16,
    pub(crate) key_hash: String,
    pub(crate) device_id: String,
    pub(crate) enabled: bool,
    /// The connection's state; `None` when the host is disabled.
    pub(crate) state: Option<DaemonState>,
    /// A peer credential on the host is still to be revoked.
    pub(crate) revoke_pending: bool,
}

fn no_token_state() -> DaemonState {
    DaemonState::Refused {
        reason: RefusedReason::NoToken,
        message: "no token in the keychain for this host, pair again".to_owned(),
    }
}

pub(crate) struct HostService<P, C, T> {
    dir: PathBuf,
    pairer: P,
    pub(super) conns: C,
    tokens: Arc<T>,
    pub(super) changed: Arc<dyn Fn() + Send + Sync>,
    /// The list, or why the file could not be read (then nothing is written).
    list: Mutex<Result<HostList, StoreError>>,
    /// Enabled hosts with no supervisor, and why.
    degraded: Mutex<HashMap<String, DaemonState>>,
    /// Enabled hosts the startup connect has not reached yet (they read as
    /// `connecting`, not as having no token).
    starting: Mutex<HashSet<String>>,
    /// Held for the whole of every command that changes anything.
    pub(super) gate: tokio::sync::Mutex<()>,
}

impl<P: Pairer, C: Connections, T: TokenStore + 'static> HostService<P, C, T> {
    /// Reads `hosts.json` from `dir`; a corrupt file is kept as the error
    /// every command then returns, and is never overwritten.
    pub(crate) fn new(
        dir: PathBuf,
        pairer: P,
        conns: C,
        tokens: Arc<T>,
        changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let list = store::load(&dir);
        if let Err(e) = &list {
            tracing::error!("hosts: {e}; no remote host will be connected");
        }
        let starting = list.as_ref().map_or_else(
            |_| HashSet::new(),
            |l| {
                l.iter()
                    .filter(|e| e.enabled)
                    .map(|e| e.daemon_id.clone())
                    .collect()
            },
        );
        Self {
            dir,
            pairer,
            conns,
            tokens,
            changed,
            list: Mutex::new(list),
            degraded: Mutex::new(HashMap::new()),
            starting: Mutex::new(starting),
            gate: tokio::sync::Mutex::new(()),
        }
    }

    /// Runs a keychain call on the blocking pool: an OS prompt must not hold
    /// the main thread or an async worker.
    async fn keychain<R: Send + 'static>(
        &self,
        call: impl FnOnce(&T) -> Result<R, KeychainError> + Send + 'static,
    ) -> Result<R, KeychainError> {
        let tokens = Arc::clone(&self.tokens);
        tokio::task::spawn_blocking(move || call(&tokens))
            .await
            .unwrap_or_else(|e| {
                Err(KeychainError::Failed(format!(
                    "the keychain call failed: {e}"
                )))
            })
    }

    pub(super) fn snapshot(&self) -> Result<HostList, HostError> {
        self.list.lock().clone().map_err(HostError::from)
    }

    /// Writes `new` (on the blocking pool) and makes it the list. Nothing
    /// changes when it fails.
    pub(super) async fn commit(&self, new: HostList) -> Result<(), HostError> {
        self.snapshot()?;
        let dir = self.dir.clone();
        let saved = tokio::task::spawn_blocking(move || store::save(&dir, &new).map(|()| new))
            .await
            .map_err(|e| {
                HostError::new(
                    HostErrorCode::StoreFailed,
                    format!("saving the host list failed: {e}"),
                )
            })??;
        *self.list.lock() = Ok(saved);
        Ok(())
    }

    pub(super) fn view(&self, entry: &HostEntry) -> HostView {
        let state = entry.enabled.then(|| {
            self.conns
                .state(&entry.daemon_id)
                .or_else(|| self.degraded.lock().get(&entry.daemon_id).cloned())
                .or_else(|| {
                    self.starting
                        .lock()
                        .contains(&entry.daemon_id)
                        .then_some(DaemonState::Connecting)
                })
                .unwrap_or_else(no_token_state)
        });
        HostView {
            daemon_id: entry.daemon_id.clone(),
            name: entry.name.clone(),
            address: entry.address.clone(),
            port: entry.port,
            key_hash: entry.key_hash.clone(),
            device_id: entry.device_id.clone(),
            enabled: entry.enabled,
            state,
            revoke_pending: entry.pending_revoke.is_some(),
        }
    }

    /// Every host in list order with its live state.
    ///
    /// # Errors
    /// `store_failed` when `hosts.json` is unreadable.
    pub(crate) fn list(&self) -> Result<Vec<HostView>, HostError> {
        Ok(self.snapshot()?.iter().map(|e| self.view(e)).collect())
    }

    /// Starts `entry` with the token read for it: a connection, or the
    /// no-token state when the keychain has none.
    async fn start_with(&self, entry: &HostEntry, token: Option<String>) {
        let id = &entry.daemon_id;
        if let Some(token) = token {
            self.degraded.lock().remove(id);
            self.conns.connect(entry, &token).await;
        } else {
            self.conns.remove(id);
            self.degraded.lock().insert(id.clone(), no_token_state());
        }
    }

    /// Pairs with a host and connects it. The order matters: nothing is sent
    /// before the input and the keychain are known good, because the code is
    /// single-use.
    ///
    /// # Errors
    /// See [`HostErrorCode`].
    pub(crate) async fn pair(
        &self,
        address: &str,
        port: u32,
        pairing_string: &str,
        device_name: &str,
    ) -> Result<HostView, HostError> {
        let address = validate_address(address).map_err(HostError::invalid_address)?;
        let port = validate_port(port).map_err(HostError::invalid_port)?;
        let parsed = skein_proto::devices::parse_pairing_string(pairing_string)
            .ok_or_else(HostError::invalid_pairing_string)?;
        let _gate = self.gate.lock().await;
        self.snapshot()?;
        self.keychain(TokenStore::probe).await?;
        let device_name = Some(device_name.trim()).filter(|n| !n.is_empty());
        let addr = super::model::format_addr(&address, port);
        let answer = self
            .pairer
            .pair(&addr, &parsed.key_hash, &parsed.code, device_name)
            .await
            .map_err(|e| from_pair_error(&e))?;
        let id = answer.daemon_id.clone();
        // From here the device exists on the host: every failure says so.
        if self.conns.local_daemon_id().as_deref() == Some(id.as_str()) {
            return Err(HostError::is_local(&answer.device_id));
        }
        self.unlink_replaced(&id).await;
        // What a re-pair replaces, to put back if the file cannot be saved.
        let previous = {
            let id = id.clone();
            self.keychain(move |t| t.get(&id)).await.ok().flatten()
        };
        let stored = {
            let (id, token) = (id.clone(), answer.token.clone());
            self.keychain(move |t| t.set(&id, &token)).await
        };
        if let Err(e) = stored {
            let mut error = HostError::from(e);
            error.message = format!(
                "{}; the device {} was created on the host and its token was not kept, \
                 remove it there with `skeind devices revoke {}`",
                error.message, answer.device_id, answer.device_id
            );
            return Err(error);
        }
        let mut entry = HostEntry {
            daemon_id: id.clone(),
            name: if answer.host_name.trim().is_empty() {
                address.clone()
            } else {
                answer.host_name.clone()
            },
            address,
            port,
            key_hash: parsed.key_hash,
            device_id: answer.device_id.clone(),
            enabled: true,
            peer_credential_id: None,
            pending_revoke: None,
        };
        // Read again: the list is not the one from before the network call.
        let committed = match self.snapshot() {
            Ok(mut list) => {
                // What a replaced link left on the host is still to be revoked.
                entry.pending_revoke = list.get(&id).and_then(|old| {
                    old.peer_credential_id
                        .clone()
                        .or_else(|| old.pending_revoke.clone())
                });
                list.upsert(entry.clone());
                self.commit(list).await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = committed {
            let restored = {
                let id = id.clone();
                self.keychain(move |t| match &previous {
                    Some(old) => t.set(&id, old),
                    None => t.delete(&id),
                })
                .await
            };
            if let Err(k) = restored {
                tracing::warn!("hosts: could not undo the token of {id}: {k}");
            }
            return Err(HostError::new(
                HostErrorCode::StoreFailed,
                format!(
                    "{}; the device {} was created on the host and its token was not kept, \
                     remove it there with `skeind devices revoke {}`",
                    e.message, answer.device_id, answer.device_id
                ),
            ));
        }
        self.starting.lock().remove(&id);
        self.start_with(&entry, Some(answer.token)).await;
        self.flush_pending(&id).await;
        (self.changed)();
        tracing::info!("hosts: paired with {id}");
        Ok(self.current_view(&entry))
    }

    /// Enables or disables a host. Enabling reads the token first (a keychain
    /// error changes nothing); disabling keeps the token.
    ///
    /// # Errors
    /// `unknown_host`, a keychain error, `store_failed`.
    pub(crate) async fn set_enabled(
        &self,
        daemon_id: &str,
        enabled: bool,
    ) -> Result<HostView, HostError> {
        let _gate = self.gate.lock().await;
        let mut list = self.snapshot()?;
        let entry = list
            .get(daemon_id)
            .cloned()
            .ok_or_else(|| HostError::unknown_host(daemon_id))?;
        if entry.enabled == enabled && (!enabled || self.conns.state(daemon_id).is_some()) {
            return Ok(self.view(&entry));
        }
        let token = if enabled {
            let id = daemon_id.to_owned();
            self.keychain(move |t| t.get(&id)).await?
        } else {
            None
        };
        let Some(updated) = list.set_enabled(daemon_id, enabled).cloned() else {
            return Err(HostError::unknown_host(daemon_id));
        };
        self.commit(list).await?;
        self.starting.lock().remove(daemon_id);
        self.send_enabled(daemon_id, enabled).await;
        if enabled {
            self.start_with(&updated, token).await;
        } else {
            self.conns.remove(daemon_id);
            self.degraded.lock().remove(daemon_id);
        }
        (self.changed)();
        Ok(self.view(&updated))
    }

    /// Removes a host and its token, unlinking it first. A keychain failure
    /// is reported, but the host is gone from the list.
    ///
    /// # Errors
    /// `unknown_host`, `link_failed` or `store_failed` (nothing removed), or
    /// the keychain's error after the removal.
    pub(crate) async fn remove(&self, daemon_id: &str) -> Result<(), HostError> {
        let _gate = self.gate.lock().await;
        let entry = self
            .snapshot()?
            .get(daemon_id)
            .cloned()
            .ok_or_else(|| HostError::unknown_host(daemon_id))?;
        self.unlink_before_remove(&entry).await?;
        let mut list = self.snapshot()?;
        if list.remove(daemon_id).is_none() {
            return Err(HostError::unknown_host(daemon_id));
        }
        self.commit(list).await?;
        self.conns.remove(daemon_id);
        self.degraded.lock().remove(daemon_id);
        self.starting.lock().remove(daemon_id);
        let deleted = {
            let id = daemon_id.to_owned();
            self.keychain(move |t| t.delete(&id)).await
        };
        (self.changed)();
        match deleted {
            Ok(()) => Ok(()),
            Err(e) => {
                let mut error = HostError::from(e);
                error.message = format!(
                    "the host was removed from the list, but its token could not be deleted \
                     from the keychain: {}",
                    error.message
                );
                Err(error)
            }
        }
    }

    /// A new connect attempt. With no supervisor (no token earlier) the
    /// enable path runs again, so a token added since is picked up.
    ///
    /// # Errors
    /// `unknown_host`, or the keychain's error when it is read again.
    pub(crate) async fn retry(&self, daemon_id: &str) -> Result<(), HostError> {
        let entry = self
            .snapshot()?
            .get(daemon_id)
            .cloned()
            .ok_or_else(|| HostError::unknown_host(daemon_id))?;
        if !entry.enabled {
            return Ok(());
        }
        if !self.conns.retry(daemon_id).await {
            // The enable path changes state, so it takes its turn and looks
            // again at what the list and the set are by then.
            let _gate = self.gate.lock().await;
            let current = self.snapshot()?.get(daemon_id).cloned();
            if let Some(entry) = current.filter(|e| e.enabled)
                && self.conns.state(daemon_id).is_none()
            {
                let id = daemon_id.to_owned();
                let token = self.keychain(move |t| t.get(&id)).await?;
                self.starting.lock().remove(daemon_id);
                self.start_with(&entry, token).await;
            }
        }
        (self.changed)();
        Ok(())
    }

    /// Startup: connects every enabled host, all at once, and returns when
    /// each has had its first attempt. Never fails: a keychain error is that
    /// host's state.
    pub(crate) async fn start_enabled(self: &Arc<Self>)
    where
        P: 'static,
        C: 'static,
        T: 'static,
    {
        let _gate = self.gate.lock().await;
        let Ok(list) = self.snapshot() else {
            self.starting.lock().clear();
            return;
        };
        let mut set = JoinSet::new();
        for entry in list.iter().filter(|e| e.enabled).cloned() {
            let service = Arc::clone(self);
            set.spawn(async move {
                let id = entry.daemon_id.clone();
                let token = {
                    let id = id.clone();
                    service.keychain(move |t| t.get(&id)).await
                };
                match token {
                    Ok(token) => service.start_with(&entry, token).await,
                    Err(e) => {
                        tracing::warn!("hosts: token of {id} unreadable: {e}");
                        service.degraded.lock().insert(
                            id.clone(),
                            DaemonState::Failed {
                                message: format!("could not read the token: {e}"),
                            },
                        );
                    }
                }
                service.starting.lock().remove(&id);
            });
        }
        while set.join_next().await.is_some() {}
        self.starting.lock().clear();
        (self.changed)();
    }
}
