//! One daemon's link slot: forwards to whichever `SocketLink` is current, and
//! answers at once with an error when there is none. Each supervisor owns
//! one; the `DaemonSet` is what the app manages and picks by daemon id.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use parking_lot::RwLock;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Request, Response};

use crate::socket_link::SocketLink;

/// What a request gets while no daemon is connected.
pub(crate) const NOT_CONNECTED: &str = "the Skein daemon is not connected";

/// A [`DaemonLink`] whose target is swapped by the supervisor.
#[derive(Default)]
pub(crate) struct SwapLink {
    current: RwLock<Option<Arc<SocketLink>>>,
}

impl SwapLink {
    pub(crate) fn set(&self, link: Option<Arc<SocketLink>>) {
        *self.current.write() = link;
    }

    pub(crate) fn get(&self) -> Option<Arc<SocketLink>> {
        self.current.read().clone()
    }
}

impl DaemonLink for SwapLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        match self.get() {
            Some(link) => link.request(request, stream),
            None => Box::pin(async { Err(NOT_CONNECTED.to_owned()) }),
        }
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        match self.get() {
            Some(link) => link.request_now(request, stream),
            None => Err(NOT_CONNECTED.to_owned()),
        }
    }

    fn request_ordered(&self, request: Request) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        match self.get() {
            Some(link) => link.request_ordered(request),
            None => Box::pin(async { Err(NOT_CONNECTED.to_owned()) }),
        }
    }
}
