//! The network listener's accept loop (#978): bind, the pre-auth limits, one
//! task per TCP connection, and shutdown mirroring `SocketServer::serve_until`.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use parking_lot::Mutex;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use super::NetLimits;
use super::upgrade::{self, UpgradeCtx};
use crate::client_router::ClientRouter;
use crate::devices::Devices;
use crate::event_seq::SeqEventSink;
use crate::transport::DaemonLink;
use crate::transport::connection::{HelloInfo, Shared};
use crate::transport::shutdown::SHUTDOWN_FLUSH_TIMEOUT;

/// What the listener needs besides the handler: who may connect, the TLS
/// identity and the bounds.
pub struct NetConfig {
    pub devices: Devices,
    pub tls: Arc<rustls::ServerConfig>,
    pub limits: NetLimits,
}

/// A bound TCP port nothing is served on yet.
pub struct ClaimedNet {
    tcp: TcpListener,
}

impl ClaimedNet {
    /// The address actually bound (port 0 resolves here).
    ///
    /// # Errors
    /// The socket cannot report its address.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }

    /// Adds what needs a built daemon, as `ClaimedEndpoint::attach` does for
    /// the local socket. Remote connections get their own `Shared`.
    #[must_use]
    pub fn attach(
        self,
        handler: Arc<dyn DaemonLink>,
        info: HelloInfo,
        events: Arc<SeqEventSink>,
        clients: Option<Arc<ClientRouter>>,
        config: NetConfig,
    ) -> NetListener {
        let mut shared = Shared::new(handler, events, info);
        shared.clients = clients;
        NetListener {
            tcp: self.tcp,
            shared: Arc::new(shared),
            devices: config.devices,
            acceptor: TlsAcceptor::from(config.tls),
            limits: Arc::new(config.limits),
        }
    }
}

/// The network listener.
pub struct NetListener {
    tcp: TcpListener,
    shared: Arc<Shared>,
    devices: Devices,
    acceptor: TlsAcceptor,
    limits: Arc<NetLimits>,
}

impl NetListener {
    /// Binds `addr`; port 0 picks a free one (read it from the result).
    ///
    /// # Errors
    /// The address is taken or not available.
    pub async fn bind(addr: SocketAddr) -> io::Result<ClaimedNet> {
        let tcp = TcpListener::bind(addr).await?;
        tracing::info!(addr = %tcp.local_addr()?, "network listener bound");
        Ok(ClaimedNet { tcp })
    }

    /// The address bound.
    ///
    /// # Errors
    /// The socket cannot report its address.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }

    /// Accepts until `shutdown` resolves, then stops accepting, tells every
    /// live connection to close (connections still before their token are
    /// dropped) and waits, bounded as `SocketServer::serve_until` is.
    pub async fn serve_until(self, shutdown: impl Future<Output = ()> + Send) {
        let unauth = Arc::new(AtomicUsize::new(0));
        let (alive, mut ended) = mpsc::channel::<()>(1);
        tokio::pin!(shutdown);
        loop {
            let accepted = tokio::select! {
                () = &mut shutdown => break,
                accepted = self.tcp.accept() => accepted,
            };
            match accepted {
                Ok((tcp, peer)) => {
                    let Some(slot) = Slot::take(&unauth, self.limits.max_unauthenticated) else {
                        tracing::warn!(%peer, "too many unauthenticated connections, dropped");
                        continue;
                    };
                    let conn = Conn {
                        shared: Arc::clone(&self.shared),
                        devices: self.devices.clone(),
                        acceptor: self.acceptor.clone(),
                        limits: Arc::clone(&self.limits),
                        alive: alive.clone(),
                    };
                    tokio::spawn(conn.run(tcp, peer, slot));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "network accept failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
        let Self { tcp, shared, .. } = self;
        drop(tcp);
        shared.close.fire();
        drop(alive);
        let grace = SHUTDOWN_FLUSH_TIMEOUT + Duration::from_millis(500);
        if tokio::time::timeout(grace, ended.recv()).await.is_err() {
            tracing::warn!("network connections did not close in time");
        }
    }
}

/// One of the `max_unauthenticated` places; freed on drop.
pub(super) struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(count: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        if count.fetch_add(1, Ordering::SeqCst) >= max {
            count.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self(Arc::clone(count)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What one connection task owns.
struct Conn {
    shared: Arc<Shared>,
    devices: Devices,
    acceptor: TlsAcceptor,
    limits: Arc<NetLimits>,
    /// Held to the end of the connection, upgraded or not: `serve_until`
    /// waits for every holder.
    alive: mpsc::Sender<()>,
}

impl Conn {
    async fn run(self, tcp: TcpStream, peer: SocketAddr, slot: Slot) {
        let slot = Arc::new(Mutex::new(Some(slot)));
        let close = &self.shared.close;
        let handshake =
            tokio::time::timeout(self.limits.tls_handshake_timeout, self.acceptor.accept(tcp));
        let tls = tokio::select! {
            () = close.wait() => return,
            r = handshake => match r {
                Ok(Ok(tls)) => tls,
                Ok(Err(e)) => {
                    tracing::debug!(%peer, error = %e, "tls handshake failed");
                    return;
                }
                Err(_) => {
                    tracing::debug!(%peer, "tls handshake timed out");
                    return;
                }
            },
        };

        let head_seen = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(UpgradeCtx {
            shared: Arc::clone(&self.shared),
            devices: self.devices,
            limits: Arc::clone(&self.limits),
            peer,
            slot: Arc::clone(&slot),
            head_seen: Arc::clone(&head_seen),
            alive: self.alive,
        });
        let service = TowerToHyperService::new(upgrade::router(ctx));
        // One request per connection: an unauthenticated peer cannot keep a
        // connection by sending requests that end in 401.
        let conn = hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(tls), service)
            .with_upgrades();
        // The head must be complete within `http_header_timeout` of the
        // handshake, however the bytes arrive; once the handler has run, the
        // response gets the same time again. An upgrade ends `conn` at once.
        let header_timeout = self.limits.http_header_timeout;
        let watchdog = async {
            tokio::time::sleep(header_timeout).await;
            if head_seen.load(Ordering::SeqCst) {
                tokio::time::sleep(header_timeout).await;
            }
        };
        tokio::select! {
            () = close.wait() => {}
            () = watchdog => tracing::debug!(%peer, "http request timed out"),
            r = conn => {
                if let Err(e) = r {
                    tracing::debug!(%peer, error = %e, "http connection ended");
                }
            }
        }
        // `slot` drops with the last of its holders.
    }
}
