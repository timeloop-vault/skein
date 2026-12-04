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

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use skein_proto::{Request, Response};

use crate::agent_api::client::{ClientRequests, WebviewCapture};
use crate::dispatch::{ClientStream, Dispatcher};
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

    /// For commands that are synchronous today and must stay ordered and
    /// non-yielding (`pty_write` and friends).
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response;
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

    /// Polls the same dispatch future once; a request that would yield is an
    /// error naming it, so a command meant to be synchronous cannot quietly
    /// start waiting.
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        let name = request.name_parts();
        self.dispatcher
            .dispatch(request, stream)
            .now_or_never()
            .unwrap_or_else(|| Err(format!("{name} would yield; use request")))
    }
}
