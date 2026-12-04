//! A [`DaemonLink`] over skeind's local socket (#795).
//!
//! `SocketLink` wraps a connected `skein_client::Client`, so the commands'
//! managed `Link` can later point at a daemon in another process. It lives
//! here because `DaemonLink` and `ClientStream` belong to `skein-daemon`,
//! which `skein-client` must not depend on; the app is the one crate that
//! sees both.
//!
//! Nothing constructs it in production until the cutover (#800): the app
//! still runs the daemon in-process. Plain requests, streaming commands (a
//! request with a `ClientStream`, #796) and the synchronous `request_now`
//! path all travel. A stream's items are decoded and handed to the command's
//! sink by a forwarder task (`forward.rs`) spawned on the runtime handle.
//! The stream checks the dispatcher makes (`needs a stream`, `does not take
//! a stream`) are repeated here, so a mismatch never reaches the daemon.

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
mod forward;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use skein_client::Client;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Request, Response};

use forward::{forward, kind_of};

/// How long a synchronous request waits for the daemon. A sync Tauri command
/// blocks its thread, and a wedged daemon must not hang the UI forever.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
const SYNC_TIMEOUT: Duration = Duration::from_secs(10);

/// The daemon behind a socket connection.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
pub(crate) struct SocketLink {
    client: Client,
    runtime: tokio::runtime::Handle,
}

/// Checks the request and its stream agree, the way the dispatcher would.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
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

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
impl SocketLink {
    /// `runtime` is where stream forwarders are spawned, since the sync
    /// callers of `request_now` are not on it.
    pub(crate) fn new(client: Client, runtime: tokio::runtime::Handle) -> Self {
        Self { client, runtime }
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
                self.runtime.spawn(forward(receiver, stream));
                Box::pin(response)
            }
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    /// Blocks the calling thread, for at most `SYNC_TIMEOUT`; must not be
    /// called from an async context. Matches how the sync Tauri commands
    /// call `now_json`.
    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        check_stream(&request, stream.as_ref())?;
        let Some(stream) = stream else {
            return self.client.request_now_blocking(request, SYNC_TIMEOUT);
        };
        let (response, receiver) = self
            .client
            .request_stream_now_blocking(request, SYNC_TIMEOUT);
        if let Some(receiver) = receiver {
            self.runtime.spawn(forward(receiver, stream));
        }
        response
    }
}

#[cfg(test)]
mod tests;
