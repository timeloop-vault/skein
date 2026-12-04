//! Screenshots through the router (#797): the attached local client first,
//! then each peer that announced `capture`, one at a time in connection
//! order, falling to the next when one fails.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use skein_proto::request::Reply;
use skein_proto::wire::{Capability, CaptureRect, ClientCall, png_size};

use super::peers::Peer;
use super::{ClientRouter, NO_WEBVIEW, Responder};
use crate::agent_api::client::{Rect, Shot, WebviewCapture};

/// What one peer gets to answer a capture. The caller's own limit is a
/// little longer, so a second peer can still be tried after a slow first.
const PEER_CAPTURE_TIMEOUT: Duration = Duration::from_secs(3);

/// The one callback, handed to whichever client ends up answering.
type Done = Arc<Mutex<Option<Box<dyn FnOnce(Result<Shot, String>) + Send>>>>;

fn finish(done: &Done, result: Result<Shot, String>) {
    let callback = done.lock().take();
    if let Some(callback) = callback {
        callback(result);
    }
}

impl WebviewCapture for ClientRouter {
    /// The attached local client first, then the peers that can capture, one
    /// at a time. A local failure reported later through `done` moves on to
    /// the peers too.
    fn capture(
        &self,
        rect: Rect,
        scale: f64,
        done: Box<dyn FnOnce(Result<Shot, String>) + Send>,
    ) -> Result<(), String> {
        let done: Done = Arc::new(Mutex::new(Some(done)));
        let peers = self.peers_with(Capability::Capture);
        let mut local_error = None;
        if self.local_attached() {
            let slot = Arc::clone(&done);
            let fallback = peers.clone();
            let runtime = tokio::runtime::Handle::try_current().ok();
            let local_done = Box::new(move |result: Result<Shot, String>| match result {
                Ok(found) => finish(&slot, Ok(found)),
                Err(e) => spawn_peers(runtime, fallback, rect, scale, slot, Some(e)),
            });
            match self.local_capture.capture(rect, scale, local_done) {
                Ok(()) => return Ok(()),
                Err(e) => local_error = Some(e),
            }
        }
        if peers.is_empty() {
            return Err(local_error.unwrap_or_else(|| "no client can capture".to_owned()));
        }
        let local_error = local_error;
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| "no async runtime to ask a client for a capture".to_owned())?;
        spawn_peers(Some(runtime), peers, rect, scale, done, local_error);
        Ok(())
    }
}

impl ClientRouter {
    /// Capture from exactly the client that answered an earlier request, never
    /// another: its rectangle and pixel ratio mean nothing in a different
    /// webview. `done` gets the result.
    ///
    /// # Errors
    /// The client is no longer attached or connected, cannot capture, or
    /// refused to start (an unavailable error, [`NO_WEBVIEW`] prefixed).
    pub fn capture_from(
        &self,
        responder: Responder,
        rect: Rect,
        scale: f64,
        done: Box<dyn FnOnce(Result<Shot, String>) + Send>,
    ) -> Result<(), String> {
        match responder {
            Responder::Local => {
                if !self.local_attached() {
                    return Err(format!("{NO_WEBVIEW}: the app is no longer attached"));
                }
                self.local_capture.capture(rect, scale, done)
            }
            Responder::Peer(id) => {
                let peer = self
                    .peers_with(Capability::Capture)
                    .into_iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| {
                        format!("{NO_WEBVIEW}: the client that answered is gone or cannot capture")
                    })?;
                let runtime = tokio::runtime::Handle::try_current()
                    .map_err(|_| "no async runtime to ask a client for a capture".to_owned())?;
                let done: Done = Arc::new(Mutex::new(Some(done)));
                spawn_peers(Some(runtime), vec![peer], rect, scale, done, None);
                Ok(())
            }
        }
    }
}

/// Try `peers` in turn on `runtime` and hand the outcome to `done`. `prior`
/// is the failure of the attempt before them, kept in the final error. With
/// nobody to ask, or no runtime, `done` gets that failure at once.
fn spawn_peers(
    runtime: Option<tokio::runtime::Handle>,
    peers: Vec<Arc<Peer>>,
    rect: Rect,
    scale: f64,
    done: Done,
    prior: Option<String>,
) {
    let Some(runtime) = runtime.filter(|_| !peers.is_empty()) else {
        let why = prior.unwrap_or_else(|| "no client can capture".to_owned());
        finish(&done, Err(why));
        return;
    };
    runtime.spawn(async move {
        let result = capture_peers(peers, rect, scale).await;
        let result = match (result, prior) {
            (Err(e), Some(prior)) => Err(format!("the app: {prior}; {e}")),
            (result, _) => result,
        };
        finish(&done, result);
    });
}

/// Ask each peer in turn; the first PNG wins, else every failure, labelled.
async fn capture_peers(peers: Vec<Arc<Peer>>, rect: Rect, scale: f64) -> Result<Shot, String> {
    let mut failures = Vec::new();
    for peer in peers {
        let label = peer.label();
        let call = ClientCall::Capture {
            rect: CaptureRect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            },
            scale,
        };
        let message = match peer.call(call, PEER_CAPTURE_TIMEOUT).await {
            Ok(Ok(Reply::Bytes(png))) => match png_size(&png) {
                Some((width, height)) => return Ok(Shot { png, width, height }),
                None => "the client's capture is not a PNG".to_owned(),
            },
            Ok(Ok(Reply::Json(_))) => "the client answered with JSON, not a PNG".to_owned(),
            Ok(Err(message)) => message,
            Err(e) => e.to_string(),
        };
        failures.push(format!("{label}: {message}"));
    }
    Err(failures.join("; "))
}
