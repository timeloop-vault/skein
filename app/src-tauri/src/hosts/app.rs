//! The real seams of the host service and the one setup call (#987).

use std::sync::Arc;

use skein_client::{PairError, PairResponse};
use skein_proto::wire::RemoteEndpoint;
use tauri::{AppHandle, Emitter, Manager};

use super::keychain::OsKeychain;
use super::model::HostEntry;
use super::service::{Connections, HostService, Pairer};
use crate::daemon_conn::{Config, DaemonSet, DaemonState, Seams, Supervisor};
use crate::design_forward::DesignForward;
use crate::socket_calls::SocketAgentCalls;
use crate::socket_link::page_streams::PageStreams;

/// Emitted, with no payload, whenever the host list changes.
const CHANGED_EVENT: &str = "skein://hosts-changed";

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

impl AppConnections {
    fn remote(&self, daemon_id: &str) -> Option<Supervisor> {
        // Never `resolve`: it answers with the local daemon for the local
        // daemon's id, and a remote entry of that id must not be mistaken for it.
        self.set.remote(daemon_id)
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
    tauri::async_runtime::spawn(async move { service.start_enabled().await });
    Ok(())
}
