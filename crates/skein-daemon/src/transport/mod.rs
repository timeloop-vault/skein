//! The in-process transport, both halves.
//!
//! Daemon to client: [`InProcessTransport`], the events, the requests the
//! client must answer and the screenshot capture.
//!
//! Client to daemon (#794): [`DaemonLink`], one request in, one response out.
//! [`InProcessLink`] runs it on the [`Dispatcher`] in the same process; the
//! socket server (#795) serves any [`DaemonLink`] to other processes: [`SocketServer`]
//! in `listener`, the per-connection hello and frame loop in `connection`,
//! frame reading and writing in `frame_io`. Since #796 a connection also
//! carries per-call streams (`streams`), the event subscription (`events`)
//! and `RequestNow`; `outgoing` is its one writer queue.
//!
//! [`Dispatcher`]: crate::dispatch::Dispatcher

use std::sync::Arc;

use futures_util::future::BoxFuture;
use skein_proto::{Request, Response};

use crate::agent_api::client::{ClientRequests, WebviewCapture};
use crate::dispatch::{ClientStream, Dispatcher, poll_once_now};
use crate::event_sink::SharedEventSink;

mod client_calls;
mod connection;
mod events;
mod frame_io;
mod listener;
#[cfg(unix)]
mod listener_unix;
#[cfg(windows)]
mod listener_win;
mod outgoing;
mod shutdown;
mod streams;

pub use connection::HelloInfo;
pub use listener::{ClaimedEndpoint, SocketServer};

#[cfg(test)]
mod tests;

/// What the daemon needs from its embedder to talk back to the client.
pub struct InProcessTransport {
    pub events: SharedEventSink,
    pub client: Arc<dyn ClientRequests>,
    pub capture: Arc<dyn WebviewCapture>,
}

/// How a client reaches the daemon.
pub trait DaemonLink: Send + Sync + 'static {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response>;

    /// The in-process, non-yielding path. A request whose arm can yield
    /// (`Dispatcher::yields`, one table per group) is refused with
    /// `<name> would yield; use request` before it runs, so a refusal has no
    /// side effects and does not depend on timing (#920). Ordered commands
    /// from the app use `request_ordered` since #907: blocking the main
    /// thread on a reply deadlocks on macOS.
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response;

    /// Like `request_now` without waiting (#907). The request is queued in
    /// call order before this returns, as a `RequestNow` frame the daemon
    /// handles in arrival order; only the reply is awaited, by the returned
    /// future. The default suits links that never yield: it runs
    /// `request_now` at once and hands back the finished reply.
    fn request_ordered(&self, request: Request) -> BoxFuture<'static, Response> {
        let response = self.request_now(request, None);
        Box::pin(async move { response })
    }

    /// `request` for one that arrived on socket connection `client` (the
    /// connection's id, the same number streams expose as
    /// `ClientView.client`). The default ignores the id (#983).
    fn request_from(
        &self,
        _client: u64,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.request(request, stream)
    }

    /// `request_now` for one that arrived on socket connection `client`.
    fn request_now_from(
        &self,
        _client: u64,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Response {
        self.request_now(request, stream)
    }

    /// Socket connection `client` is gone (called once per connection that
    /// got past the handshake). The default does nothing (#983).
    fn client_closed(&self, _client: u64) {}
}

/// The link to a daemon in this process.
pub struct InProcessLink {
    dispatcher: Arc<Dispatcher>,
}

impl InProcessLink {
    #[must_use]
    pub fn new(dispatcher: Arc<Dispatcher>) -> Self {
        Self { dispatcher }
    }
}

impl DaemonLink for InProcessLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.dispatcher.dispatch(request, stream)
    }

    fn request_from(
        &self,
        client: u64,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.dispatcher.dispatch_from(Some(client), request, stream)
    }

    fn request_now_from(
        &self,
        client: u64,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Response {
        self.now(Some(client), request, stream)
    }

    fn client_closed(&self, client: u64) {
        self.dispatcher.harness_runner.client_disconnected(client);
    }

    /// Runs a request that cannot yield, in one poll. A request whose arm
    /// can yield (`Dispatcher::yields`) is refused before it runs, so a
    /// refusal has no effect and never depends on timing (#920). A
    /// mis-flagged arm is caught by the backstop: blocking work is refused
    /// inside the poll, not queued.
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.now(None, request, stream)
    }
}

impl InProcessLink {
    fn now(&self, client: Option<u64>, request: Request, stream: Option<ClientStream>) -> Response {
        let name = request.name_parts();
        let would_yield = || Err(format!("{name} would yield; use request"));
        if Dispatcher::yields(&request) {
            return would_yield();
        }
        let fut = self.dispatcher.dispatch_from(client, request, stream);
        poll_once_now(name, fut).unwrap_or_else(|| {
            tracing::error!(request = %name, "request_now: the request yielded but its group's `yields` says it cannot; fix the table");
            would_yield()
        })
    }
}
