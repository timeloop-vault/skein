//! The daemon set and both ends of a link, faked: every call goes into one
//! ordered log, and a `peers` method can be scripted to fail or to wait.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use skein_proto::peers::PeerMinted;
use skein_proto::request::PeerLink;
use tokio::sync::Notify;

use super::connected;
use crate::daemon_conn::DaemonState;
use crate::hosts::model::HostEntry;
use crate::hosts::peers::Peers;
use crate::hosts::service::Connections;

/// The peer token every mint answers with; it may only reach `peers.link`.
pub(super) const PEER_TOKEN: &str = "peer-token-sentinel";

type Block = (&'static str, Arc<Notify>);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Call {
    Connect(String),
    Remove(String),
    Mint {
        host: String,
        own: String,
        name: String,
    },
    Revoke {
        host: String,
        own: String,
        credential: String,
    },
    Link(PeerLink),
    Unlink(String),
    SetEnabled(String, bool),
}

#[derive(Clone, Default)]
pub(super) struct FakeConns {
    pub(super) local: Arc<Mutex<Option<String>>>,
    pub(super) own_name: Arc<Mutex<Option<String>>>,
    /// (daemon id, token) per connect.
    pub(super) connects: Arc<Mutex<Vec<(String, String)>>>,
    pub(super) states: Arc<Mutex<HashMap<String, DaemonState>>>,
    pub(super) retries: Arc<Mutex<Vec<String>>>,
    pub(super) removes: Arc<Mutex<Vec<String>>>,
    pub(super) log: Arc<Mutex<Vec<Call>>>,
    /// The error per `method` or `method host`, until taken out.
    failures: Arc<Mutex<HashMap<String, String>>>,
    /// The `peers` method whose calls wait here once logged.
    pub(super) block: Arc<Mutex<Option<Block>>>,
    /// Notified when a blocked call has been logged.
    pub(super) entered: Arc<Notify>,
    /// `hosts.json`, to see what was saved when a `peers` call arrived.
    pub(super) file: Arc<Mutex<Option<PathBuf>>>,
    pub(super) seen: Arc<Mutex<Vec<(&'static str, String)>>>,
    mints: Arc<Mutex<u32>>,
}

impl FakeConns {
    /// `what` is a method name, or `"method host"` for one host only.
    pub(super) fn fail(&self, what: &str, error: &str) {
        self.failures
            .lock()
            .insert(what.to_owned(), error.to_owned());
    }

    pub(super) fn heal(&self) {
        self.failures.lock().clear();
    }

    /// The log so far, which starts again from empty.
    pub(super) fn take_log(&self) -> Vec<Call> {
        std::mem::take(&mut *self.log.lock())
    }

    async fn peer_call(&self, method: &'static str, host: &str, call: Call) -> Result<(), String> {
        self.log.lock().push(call);
        let file = self.file.lock().clone();
        if let Some(file) = file {
            let content = std::fs::read_to_string(file).unwrap_or_default();
            self.seen.lock().push((method, content));
        }
        let block = self.block.lock().clone();
        if let Some((_, release)) = block.filter(|(m, _)| *m == method) {
            self.entered.notify_one();
            release.notified().await;
        }
        let failures = self.failures.lock();
        failures
            .get(&format!("{method} {host}"))
            .or_else(|| failures.get(method))
            .map_or(Ok(()), |e| Err(e.clone()))
    }
}

impl Connections for FakeConns {
    fn local_daemon_id(&self) -> Option<String> {
        self.local.lock().clone()
    }

    async fn connect(&self, entry: &HostEntry, token: &str) -> DaemonState {
        self.log.lock().push(Call::Connect(entry.daemon_id.clone()));
        self.connects
            .lock()
            .push((entry.daemon_id.clone(), token.to_owned()));
        self.states
            .lock()
            .insert(entry.daemon_id.clone(), connected());
        connected()
    }

    async fn retry(&self, daemon_id: &str) -> bool {
        let known = self.states.lock().contains_key(daemon_id);
        if known {
            self.retries.lock().push(daemon_id.to_owned());
        }
        known
    }

    fn remove(&self, daemon_id: &str) -> bool {
        self.log.lock().push(Call::Remove(daemon_id.to_owned()));
        self.removes.lock().push(daemon_id.to_owned());
        self.states.lock().remove(daemon_id).is_some()
    }

    fn state(&self, daemon_id: &str) -> Option<DaemonState> {
        self.states.lock().get(daemon_id).cloned()
    }
}

impl Peers for FakeConns {
    async fn mint(&self, host_id: &str, own: &str, name: &str) -> Result<PeerMinted, String> {
        let call = Call::Mint {
            host: host_id.to_owned(),
            own: own.to_owned(),
            name: name.to_owned(),
        };
        self.peer_call("mint", host_id, call).await?;
        let mut mints = self.mints.lock();
        *mints += 1;
        Ok(PeerMinted {
            credential_id: format!("cred-{host_id}-{mints}"),
            token: PEER_TOKEN.to_owned(),
        })
    }

    async fn revoke(&self, host: &str, own: &str, credential: &str) -> Result<(), String> {
        let call = Call::Revoke {
            host: host.to_owned(),
            own: own.to_owned(),
            credential: credential.to_owned(),
        };
        self.peer_call("revoke", host, call).await
    }

    async fn link(&self, link: PeerLink) -> Result<(), String> {
        let host = link.daemon_id.clone();
        self.peer_call("link", &host, Call::Link(link)).await
    }

    async fn unlink(&self, host_id: &str) -> Result<(), String> {
        let call = Call::Unlink(host_id.to_owned());
        self.peer_call("unlink", host_id, call).await
    }

    async fn set_enabled(&self, host_id: &str, enabled: bool) -> Result<(), String> {
        let call = Call::SetEnabled(host_id.to_owned(), enabled);
        self.peer_call("set_enabled", host_id, call).await
    }

    fn own_name(&self) -> Option<String> {
        self.own_name.lock().clone()
    }
}
