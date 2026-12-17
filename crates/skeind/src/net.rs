//! The optional network listener (#978): `--listen <addr:port>`.
//!
//! It is prepared before the daemon is built, so a busy port, a bad address or
//! an unusable TLS identity stops the start (never half listening), and served
//! beside the local socket with its own shutdown trigger.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use skein_daemon::daemon::Daemon;
use skein_daemon::tls_identity::TlsIdentity;
use skein_daemon::transport::{
    ClaimedNet, DaemonLink, HelloInfo, NetConfig, NetLimits, NetListener, server_config,
};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// A bound port and its TLS configuration, nothing served yet.
pub struct PreparedNet {
    claimed: ClaimedNet,
    tls: Arc<rustls::ServerConfig>,
    addr: SocketAddr,
}

/// A running network listener.
pub struct NetServer {
    close: oneshot::Sender<()>,
    serving: JoinHandle<()>,
}

/// Binds `addr` and loads (or creates) the TLS identity under `data_dir`.
///
/// # Errors
/// A message naming the address when the bind fails, or the cause when the
/// TLS identity cannot be loaded or made.
pub async fn prepare(addr: SocketAddr, data_dir: &Path) -> Result<PreparedNet, String> {
    let claimed = NetListener::bind(addr)
        .await
        .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    let bound = claimed
        .local_addr()
        .map_err(|e| format!("cannot read the address bound for {addr}: {e}"))?;
    let identity = TlsIdentity::load_or_create(data_dir)
        .map_err(|e| format!("cannot load the TLS identity for {bound}: {e}"))?;
    let tls = server_config(&identity)
        .map_err(|e| format!("cannot build the TLS configuration for {bound}: {e}"))?;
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
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves with the handler, hello and sinks the local socket has.
    pub fn serve(self, link: Arc<dyn DaemonLink>, info: HelloInfo, d: &Daemon) -> NetServer {
        let listener = self.claimed.attach(
            link,
            info,
            Arc::clone(&d.event_seq),
            Some(Arc::clone(&d.clients)),
            NetConfig {
                devices: d.devices.clone(),
                tls: self.tls,
                limits: NetLimits::default(),
            },
        );
        let (close, closing) = oneshot::channel::<()>();
        let serving = tokio::spawn(listener.serve_until(async {
            let _ = closing.await;
        }));
        NetServer { close, serving }
    }
}

impl NetServer {
    /// Tells the listener to stop; the handle ends when it has.
    pub fn close(self) -> JoinHandle<()> {
        let _ = self.close.send(());
        self.serving
    }
}
