//! Shared by the command forwarders (#794): a daemon-bound command builds a
//! `Request`, sends it over a `DaemonLink` and unwraps the reply.
//!
//! Which daemon (#985): a forwarder takes `daemon: DaemonArg`, a command
//! argument Tauri fills from the optional `daemon` key of the invoke (a daemon
//! id; absent or null is the local daemon). It resolves through the managed
//! `DaemonSet`, and an unknown id rejects the invoke with the set's error. The
//! parameter must be named `daemon`: the name is the JS argument key.

use std::ops::Deref;
use std::sync::Arc;

use serde::Deserialize;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Reply, Request, Response};
use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tauri::{Manager, Runtime};

use crate::daemon_conn::DaemonSet;
use crate::socket_link::page_streams::with_page_gen;

/// A daemon's link, as the helpers below take it.
pub(crate) type Link = Arc<dyn DaemonLink>;

/// The link of the daemon a command was asked to talk to: `daemon: DaemonArg`.
pub(crate) struct DaemonArg(Link, Option<String>);

impl DaemonArg {
    /// The daemon id the invoke named; none is the local daemon.
    pub(crate) fn id(&self) -> Option<&str> {
        self.1.as_deref()
    }
}

impl Deref for DaemonArg {
    type Target = Link;

    fn deref(&self) -> &Link {
        &self.0
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for DaemonArg {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let message = command.message;
        let set = message
            .webview_ref()
            .try_state::<DaemonSet>()
            .ok_or_else(|| InvokeError::from("the daemon set is not managed"))?;
        // `Option` reads a missing key as none, like any optional argument.
        let id = Option::<String>::deserialize(command)
            .map_err(|e| InvokeError::from(format!("invalid `daemon` argument: {e}")))?;
        let link = set.link(id.as_deref()).map_err(InvokeError::from)?;
        Ok(Self(link, id))
    }
}

/// The JSON a command returns to the webview.
pub(crate) fn json_reply(response: Response) -> Result<serde_json::Value, String> {
    match response? {
        Reply::Json(v) => Ok(v),
        Reply::Bytes(_) => Err("the daemon answered with bytes, expected json".to_owned()),
    }
}

/// An async command's whole body: send, await, unwrap.
pub(crate) async fn call_json(link: &Link, request: Request) -> Result<serde_json::Value, String> {
    json_reply(link.request(request, None).await)
}

/// An async command that opens a stream: send the request with its sink,
/// await, unwrap. `page_gen` is the generation of the page that asked, so a
/// forwarder from a page that has since been reset is closed (#933).
pub(crate) async fn call_json_stream(
    link: &Link,
    request: Request,
    stream: ClientStream,
    page_gen: Option<u64>,
) -> Result<serde_json::Value, String> {
    let call = async { json_reply(link.request(request, Some(stream)).await) };
    with_page_gen(page_gen, call).await
}

/// Fire-and-forget for the sync commands that must keep call order (#907):
/// the request is queued on the calling thread, in order, and a task logs
/// a failed reply. Nothing waits, so the main thread cannot deadlock on it.
/// The failure is logged at debug, not warn: typing into an exited or unknown
/// PTY, or while the daemon is disconnected, would otherwise log one warning
/// per keystroke.
pub(crate) fn send_ordered(link: &Link, request: Request, what: &'static str) {
    let reply = link.request_ordered(request);
    tauri::async_runtime::spawn(async move {
        if let Err(e) = reply.await {
            tracing::debug!("{what}: {e}");
        }
    });
}

/// An async command that answers with raw bytes (an `ArrayBuffer` in the webview).
pub(crate) async fn call_bytes(
    link: &Link,
    request: Request,
) -> Result<tauri::ipc::Response, String> {
    match link.request(request, None).await? {
        Reply::Bytes(b) => Ok(tauri::ipc::Response::new(b)),
        Reply::Json(_) => Err("the daemon answered with json, expected bytes".to_owned()),
    }
}

#[cfg(test)]
mod tests;
