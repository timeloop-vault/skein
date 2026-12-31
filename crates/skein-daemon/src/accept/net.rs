//! The network listener's bind and TLS setup (#978), shared by `--listen` and
//! the accept setting (#1208). [`super::AcceptService`] serves and closes it.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use crate::client_router::ClientRouter;
use crate::devices::Devices;
use crate::event_seq::SeqEventSink;
use crate::tls_identity::TlsIdentity;
use crate::transport::{
    ClaimedNet, DaemonLink, HelloInfo, NetConfig, NetLimits, NetListener, server_config,
};

/// A bound port and its TLS configuration, nothing served yet.
pub struct PreparedNet {
    claimed: ClaimedNet,
    tls: Arc<rustls::ServerConfig>,
    addr: SocketAddr,
}

/// Loads (or creates) the TLS identity under `data_dir`, then binds `addr`:
/// a broken identity never binds the port.
///
/// # Errors
/// A message naming the address asked for.
pub async fn prepare(addr: SocketAddr, data_dir: &Path) -> Result<PreparedNet, String> {
    let data_dir = data_dir.to_path_buf();
    let identity = tokio::task::spawn_blocking(move || TlsIdentity::load_or_create(&data_dir))
        .await
        .map_err(|e| format!("loading the TLS identity for {addr} did not finish: {e}"))?
        .map_err(|e| format!("cannot load the TLS identity for {addr}: {e}"))?;
    let tls = server_config(&identity)
        .map_err(|e| format!("cannot build the TLS configuration for {addr}: {e}"))?;
    let claimed = NetListener::bind(addr)
        .await
        .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    let bound = claimed
        .local_addr()
        .map_err(|e| format!("cannot read the address bound for {addr}: {e}"))?;
    if bound.ip().is_unspecified() {
        tracing::warn!(
            addr = %bound,
            "skeind is listening on every interface of this machine; \
             the address should be the private overlay network's"
        );
    }
    // The key hash is public (`skeind pair` shows it); the key never is.
    tracing::info!(
        addr = %bound,
        key_hash = identity.spki_sha256_hex(),
        "skeind accepts paired devices"
    );
    Ok(PreparedNet {
        claimed,
        tls,
        addr: bound,
    })
}

impl PreparedNet {
    /// The address actually bound (port 0 resolved).
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The listener with the handler, hello and sinks the local socket has.
    pub(super) fn listener(
        self,
        link: Arc<dyn DaemonLink>,
        info: HelloInfo,
        events: Arc<SeqEventSink>,
        clients: Arc<ClientRouter>,
        devices: Devices,
    ) -> NetListener {
        self.claimed.attach(
            link,
            info,
            events,
            Some(clients),
            NetConfig {
                devices,
                tls: self.tls,
                limits: NetLimits::default(),
            },
        )
    }
}
