//! Shared by the command forwarders (#794): a daemon-bound command builds a
//! `Request`, sends it over the managed `DaemonLink` and unwraps the reply.

use std::sync::Arc;

use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Reply, Request, Response};

use crate::socket_link::page_streams::with_page_gen;

/// The managed link, as a command takes it: `link: State<'_, Link>`.
pub(crate) type Link = Arc<dyn DaemonLink>;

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
