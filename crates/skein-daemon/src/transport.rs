//! The in-process transport, both halves.
//!
//! Daemon to client: [`InProcessTransport`], the events, the requests the
//! client must answer and the screenshot capture.
//!
//! Client to daemon (#794): [`DaemonLink`], one request in, one response out.
//! [`InProcessLink`] runs it on the [`Dispatcher`] in the same process; the
//! socket link is #795.
//!
//! [`Dispatcher`]: crate::dispatch::Dispatcher

use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use skein_proto::{Request, Response};

use crate::agent_api::client::{ClientRequests, WebviewCapture};
use crate::dispatch::{ClientStream, Dispatcher};
use crate::event_sink::SharedEventSink;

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
