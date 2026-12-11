//! A [`DaemonLink`] over skeind's local socket (#795).
//!
//! `SocketLink` wraps a connected `skein_client::Client`, so the commands'
//! managed `Link` can later point at a daemon in another process. It lives
//! here because `DaemonLink` and `ClientStream` belong to `skein-daemon`,
//! which `skein-client` must not depend on; the app is the one crate that
//! sees both.
//!
//! The supervisor (`daemon_conn`) installs it once connected (#800). Plain
//! requests, streaming commands (a request with a `ClientStream`, #796) and
//! `request_ordered` all travel. The synchronous `request_now` is kept for the
//! trait, but no command uses it since #907. A stream's items are decoded and handed to the command's
//! sink by a forwarder task (`forward.rs`) spawned on the runtime handle.
//! The stream checks the dispatcher makes (`needs a stream`, `does not take
//! a stream`) are repeated here, so a mismatch never reaches the daemon.

mod forward;
pub(crate) mod page_streams;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use skein_client::Client;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Request, Response};

use forward::{forward, kind_of};
use page_streams::{PageStreams, current_page_gen};

/// How long a synchronous request waits for the daemon. A sync Tauri command
/// blocks its thread, and a wedged daemon must not hang the UI forever.
const SYNC_TIMEOUT: Duration = Duration::from_secs(10);

/// The daemon behind a socket connection.
pub(crate) struct SocketLink {
    client: Client,
    runtime: tokio::runtime::Handle,
    page_streams: Arc<PageStreams>,
}

/// Checks the request and its stream agree, the way the dispatcher would.
fn check_stream(request: &Request, stream: Option<&ClientStream>) -> Result<(), String> {
    let name = request.name_parts();
    match (request.stream_kind(), stream) {
        (None, None) => Ok(()),
        (Some(_), None) => Err(format!("{name} needs a stream")),
        (None, Some(_)) => Err(format!("{name} does not take a stream")),
        (Some(want), Some(s)) if kind_of(s) == want => Ok(()),
        (Some(want), Some(s)) => Err(format!(
            "{name} opens a {want:?} stream, not a {:?} one",
            kind_of(s)
        )),
    }
}

impl SocketLink {
    /// `runtime` is where stream forwarders are spawned, since the sync
    /// callers of `request_now` are not on it. `page_streams` is the
    /// app-wide registry the link's forwarders go in, so a page load can end
    /// them (#902); it is required because a private registry would be one
    /// nothing closes.
    pub(crate) fn new(
        client: Client,
        runtime: tokio::runtime::Handle,
        page_streams: Arc<PageStreams>,
    ) -> Self {
        Self {
            client,
            runtime,
            page_streams,
        }
    }
}

impl DaemonLink for SocketLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        if let Err(e) = check_stream(&request, stream.as_ref()) {
            return Box::pin(async move { Err(e) });
        }
        let Some(stream) = stream else {
            return Box::pin(self.client.request(request));
        };
        match self.client.request_stream(request, false) {
            Ok((response, receiver)) => {
                let task = self.runtime.spawn(forward(receiver, stream));
                self.page_streams
                    .register(&task.abort_handle(), current_page_gen());
                Box::pin(response)
            }
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    /// Blocks the calling thread, for at most `SYNC_TIMEOUT`; must not be
    /// called from an async context. No Tauri command uses it since #907:
    /// blocking the main thread on a reply can deadlock on macOS.
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        check_stream(&request, stream.as_ref())?;
        let Some(stream) = stream else {
            return self.client.request_now_blocking(request, SYNC_TIMEOUT);
        };
        let (response, receiver) = self
            .client
            .request_stream_now_blocking(request, SYNC_TIMEOUT);
        if let Some(receiver) = receiver {
            let task = self.runtime.spawn(forward(receiver, stream));
            self.page_streams.register(&task.abort_handle(), None);
        }
        response
    }

    /// Queues a `RequestNow` frame now and waits for the reply only in the
    /// returned future, so the calling (main) thread never parks (#907).
    fn request_ordered(&self, request: Request) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        if let Err(e) = check_stream(&request, None) {
            return Box::pin(async move { Err(e) });
        }
        Box::pin(self.client.request_ordered(request))
    }
}

#[cfg(test)]
mod tests;
