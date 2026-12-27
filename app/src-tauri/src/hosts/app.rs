//! The real seams of the host service and the one setup call (#987).

use std::sync::Arc;
use std::time::Duration;

use skein_client::{PairError, PairResponse};
use skein_proto::Request;
use skein_proto::peers::PeerMinted;
use skein_proto::request::{PeerLink, PeersRequest};
use skein_proto::wire::RemoteEndpoint;
use tauri::{AppHandle, Emitter, Manager};

use super::keychain::OsKeychain;
use super::model::HostEntry;
use super::peers::Peers;
use super::service::{Connections, HostService, Pairer};
use crate::commands::link::{Link, json_reply};
use crate::daemon_conn::{Config, DaemonSet, DaemonState, DaemonStateEvent, Seams, Supervisor};
use crate::design_forward::DesignForward;
use crate::socket_calls::SocketAgentCalls;
use crate::socket_link::page_streams::PageStreams;

/// Emitted, with no payload, whenever the host list changes.
const CHANGED_EVENT: &str = "skein://hosts-changed";

/// How long one `peers` request may take: the service's gate is held for it.
const PEERS_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type AppHostService = HostService<NetworkPairer, AppConnections, OsKeychain>;

/// `skein_client::pair` over the network.
pub(crate) struct NetworkPairer;

impl Pairer for NetworkPairer {
    async fn pair(
        &self,
        addr: &str,
        key_hash: &str,
        code: &str,
        device_name: Option<&str>,
    ) -> Result<PairResponse, PairError> {
        skein_client::pair(addr, key_hash, code, device_name).await
    }
}

/// The remote part of the managed [`DaemonSet`].
pub(crate) struct AppConnections {
    set: DaemonSet,
    runtime: tokio::runtime::Handle,
    seams: Seams,
    page_streams: Arc<PageStreams>,
    /// A removed host's design preview tokens stop working (#992).
    forward: Arc<DesignForward>,
}

impl Connections for AppConnections {
    fn local_daemon_id(&self) -> Option<String> {
        self.set.local().daemon_id()
    }

    async fn connect(&self, entry: &HostEntry, token: &str) -> DaemonState {
        let endpoint = RemoteEndpoint {
            addr: entry.addr(),
            key_hash: entry.key_hash.clone(),
            token: token.to_owned(),
        };
        let config = Config::remote(
            entry.daemon_id.clone(),
            endpoint,
            crate::build_info::VERSION.to_owned(),
        );
        let (supervisor, _link) = Supervisor::new(
            config,
            self.runtime.clone(),
            self.seams.clone(),
            Arc::clone(&self.page_streams),
        );
        self.set
            .add_remote(entry.daemon_id.clone(), supervisor.clone());
        supervisor.connect_remote().await
    }

    async fn retry(&self, daemon_id: &str) -> bool {
        match self.remote(daemon_id) {
            Some(supervisor) => {
                supervisor.start().await;
                true
            }
            None => false,
        }
    }

    fn remove(&self, daemon_id: &str) -> bool {
        self.forward.forget_daemon(daemon_id);
        self.set.remove_remote(daemon_id)
    }

    fn state(&self, daemon_id: &str) -> Option<DaemonState> {
        self.remote(daemon_id).map(|s| s.state())
    }
}

impl Peers for AppConnections {
    async fn mint(&self, host_id: &str, own_id: &str, name: &str) -> Result<PeerMinted, String> {
        let request = PeersRequest::Mint {
            peer_daemon_id: own_id.to_owned(),
            name: name.to_owned(),
        };
        let reply = peers_call(self.host_link(host_id)?, request).await?;
        // Never the parse error: the reply holds the token.
        serde_json::from_value(reply).map_err(|_| "bad_reply".to_owned())
    }

    async fn revoke(&self, host_id: &str, own_id: &str, credential_id: &str) -> Result<(), String> {
        let request = PeersRequest::Revoke {
            daemon_id: own_id.to_owned(),
            credential_id: Some(credential_id.to_owned()),
        };
        peers_call(self.host_link(host_id)?, request).await?;
        Ok(())
    }

    async fn link(&self, link: PeerLink) -> Result<(), String> {
        peers_call(self.local_link(), PeersRequest::Link(link)).await?;
        Ok(())
    }

    async fn unlink(&self, host_id: &str) -> Result<(), String> {
        let request = PeersRequest::Unlink {
            daemon_id: host_id.to_owned(),
        };
        peers_call(self.local_link(), request).await?;
        Ok(())
    }

    async fn set_enabled(&self, host_id: &str, enabled: bool) -> Result<(), String> {
        let request = PeersRequest::SetEnabled {
            daemon_id: host_id.to_owned(),
            enabled,
        };
        peers_call(self.local_link(), request).await?;
        Ok(())
    }

    fn own_name(&self) -> Option<String> {
        self.set.local().host_name()
    }
}

async fn peers_call(link: Link, request: PeersRequest) -> Result<serde_json::Value, String> {
    let call = link.request(Request::Peers(request), None);
    match tokio::time::timeout(PEERS_TIMEOUT, call).await {
        Ok(response) => json_reply(response),
        Err(_) => Err("timeout".to_owned()),
    }
}

impl AppConnections {
    fn local_link(&self) -> Link {
        self.set.local().link()
    }

    fn host_link(&self, daemon_id: &str) -> Result<Link, String> {
        // Not `unknown_daemon`, which would count a revoke as done.
        let supervisor = self.remote(daemon_id).ok_or("not_connected")?;
        Ok(supervisor.link())
    }

    fn remote(&self, daemon_id: &str) -> Option<Supervisor> {
        // Never `resolve`: it answers with the local daemon for the local
        // daemon's id, and a remote entry of that id must not be mistaken for it.
        self.set.remote(daemon_id)
    }
}

/// Runs what a new connection calls for. The state emitter calls this under
/// the supervisor's state lock, so it only spawns.
pub(crate) fn on_state(app: &AppHandle, event: &DaemonStateEvent) {
    if !matches!(event.state, DaemonState::Connected { .. }) {
        return;
    }
    let Some(service) = app.try_state::<Arc<AppHostService>>() else {
        return;
    };
    let service = Arc::clone(service.inner());
    if event.is_local {
        tauri::async_runtime::spawn(async move { service.on_local_connected().await });
    } else if let Some(id) = event.daemon_id.clone() {
        tauri::async_runtime::spawn(async move { service.on_host_connected(&id).await });
    }
}

/// Builds and manages the host service and connects the enabled hosts on the
/// async runtime. Call after the daemon set is managed. Never blocks or fails
/// startup on a host: a bad file or keychain only shows in the commands.
///
/// # Errors
/// The app data directory cannot be resolved.
pub(crate) fn init(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle: AppHandle = app.handle().clone();
    let dir = app.path().app_data_dir()?;
    let tauri::async_runtime::RuntimeHandle::Tokio(runtime) = tauri::async_runtime::handle();
    let connections = AppConnections {
        set: app.state::<DaemonSet>().inner().clone(),
        runtime,
        seams: crate::daemon_conn::remote_seams(
            &handle,
            app.state::<SocketAgentCalls>().inner().clone(),
        ),
        page_streams: Arc::clone(app.state::<Arc<PageStreams>>().inner()),
        forward: Arc::clone(app.state::<Arc<DesignForward>>().inner()),
    };
    let keychain = OsKeychain::new(app.config().identifier.clone());
    let changed: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Err(e) = handle.emit(CHANGED_EVENT, ()) {
            tracing::warn!(error = %e, "hosts-changed not emitted");
        }
    });
    let service: Arc<AppHostService> = Arc::new(HostService::new(
        dir,
        NetworkPairer,
        connections,
        Arc::new(keychain),
        changed,
    ));
    app.manage(Arc::clone(&service));
    // The local daemon usually connected before the service was managed, so
    // `on_state` missed it. No window is left: a connect that found no service
    // was stored before `manage` above, and this call comes after it.
    // It goes before `start_enabled`, which holds the gate for slow hosts.
    tauri::async_runtime::spawn(async move {
        service.on_local_connected().await;
        service.start_enabled().await;
    });
    Ok(())
}
