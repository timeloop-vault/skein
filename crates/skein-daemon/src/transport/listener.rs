//! The socket server (#795): binds the daemon's endpoint and accepts
//! connections, each served by `connection`. The per-OS part (named pipe,
//! Unix socket) is `listener_win` / `listener_unix`; both give a `Bound` with
//! `bind` and `accept`.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use skein_proto::wire::Endpoint;

use super::DaemonLink;
use super::connection::{HelloInfo, Shared, serve_connection};
#[cfg(unix)]
use super::listener_unix::Bound;
#[cfg(windows)]
use super::listener_win::Bound;
use super::shutdown::SHUTDOWN_FLUSH_TIMEOUT;
use crate::client_router::ClientRouter;
use crate::dispatch::ConnectionOrigin;
use crate::event_seq::SeqEventSink;

/// A bound endpoint plus what each connection needs.
pub struct SocketServer {
    bound: Bound,
    shared: Shared,
}

impl SocketServer {
    /// Lowers the per-connection stream backlog cap (tests only).
    #[cfg(test)]
    #[allow(dead_code, reason = "the stream tests inject it")]
    #[must_use]
    pub(crate) fn with_backlog_cap(mut self, cap: usize) -> Self {
        self.shared.backlog_cap = cap;
        self
    }

    /// Routes the daemon's calls to connected clients through `clients` (#797).
    #[must_use]
    pub fn with_clients(mut self, clients: Arc<ClientRouter>) -> Self {
        self.shared.clients = Some(clients);
        self
    }
}

/// An endpoint this process owns but does not serve yet: everything that can
/// fail because another daemon holds it is done. A client that connects now
/// waits for its hello reply until [`attach`](Self::attach) and `serve`.
pub struct ClaimedEndpoint {
    bound: Bound,
}

impl ClaimedEndpoint {
    /// Adds what needs a built daemon: the handler, the hello answer and the
    /// event sink (its instance id is the hello's, and its subscribers feed
    /// the connections' event streams).
    #[must_use]
    pub fn attach(
        self,
        handler: Arc<dyn DaemonLink>,
        info: HelloInfo,
        events: Arc<SeqEventSink>,
    ) -> SocketServer {
        SocketServer {
            bound: self.bound,
            shared: Shared::new(handler, events, info),
        }
    }
}

impl SocketServer {
    /// Claims `endpoint` eagerly, so "another daemon already owns it" is an
    /// error here and not later, before the daemon is built. On Windows this
    /// must run inside a tokio runtime.
    ///
    /// # Errors
    /// Another daemon owns the endpoint, or it cannot be created.
    pub fn claim(endpoint: &Endpoint) -> io::Result<ClaimedEndpoint> {
        let bound = Bound::bind(endpoint)?;
        tracing::info!(%endpoint, "socket endpoint claimed");
        Ok(ClaimedEndpoint { bound })
    }

    /// [`claim`](Self::claim) and [`attach`](ClaimedEndpoint::attach) in one.
    ///
    /// # Errors
    /// As `claim`.
    pub fn bind(
        endpoint: &Endpoint,
        handler: Arc<dyn DaemonLink>,
        info: HelloInfo,
        events: Arc<SeqEventSink>,
    ) -> io::Result<Self> {
        Ok(Self::claim(endpoint)?.attach(handler, info, events))
    }

    /// Accepts connections until the future is dropped or aborted. Each
    /// connection runs on its own task and outlives this future.
    pub async fn serve(self) {
        self.serve_until(std::future::pending()).await;
    }

    /// Accepts connections until `shutdown` resolves, then closes: stops
    /// accepting and releases the endpoint (a Unix socket file is removed),
    /// tells every open connection to close (each stops reading, lets its
    /// in-flight requests answer and its queue flush, then shuts its writer
    /// down, all within `SHUTDOWN_FLUSH_TIMEOUT`), and returns when they have
    /// ended. If the future is dropped instead, connections outlive it as
    /// with [`serve`](Self::serve).
    pub async fn serve_until(mut self, shutdown: impl Future<Output = ()> + Send) {
        let shared = Arc::new(self.shared);
        // Every connection task holds a clone; `recv` ends once all dropped.
        let (alive, mut ended) = tokio::sync::mpsc::channel::<()>(1);
        tokio::pin!(shutdown);
        loop {
            let accepted = tokio::select! {
                () = &mut shutdown => break,
                accepted = self.bound.accept() => accepted,
            };
            match accepted {
                Ok(stream) => {
                    let shared = Arc::clone(&shared);
                    let alive = alive.clone();
                    tokio::spawn(async move {
                        serve_connection(stream, shared, ConnectionOrigin::Local).await;
                        drop(alive);
                    });
                }
                Err(e) => {
                    tracing::warn!(error = %e, "socket accept failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
        self.bound.close();
        shared.close.fire();
        drop(alive);
        // Each connection bounds itself; this is the backstop for one stuck
        // somewhere that does not.
        let grace = SHUTDOWN_FLUSH_TIMEOUT + Duration::from_millis(500);
        if tokio::time::timeout(grace, ended.recv()).await.is_err() {
            tracing::warn!("socket connections did not close in time");
        }
    }
}

/// An endpoint of the other OS's kind.
pub(super) fn wrong_endpoint(endpoint: &Endpoint) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("endpoint {endpoint} is not a kind this OS can listen on"),
    )
}
