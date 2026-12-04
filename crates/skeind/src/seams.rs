//! The seams this slice does not carry over the socket yet. Each is the
//! smallest honest stand-in; the issue named on each replaces it.

use skein_daemon::agent_api::client::{ClientRequests, Rect, Shot, WebviewCapture};
use skein_daemon::agent_api::state::AgentRequest;
use skein_daemon::event_sink::EventSink;

/// The sink for "no in-process client": drops every event. Socket clients
/// get events through the `SeqEventSink`'s subscribers (#796), which sit in
/// front of this sink and are fed whether or not it keeps anything.
pub struct DroppedEvents;

impl EventSink for DroppedEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

/// Reports no client attached, so design verbs and `files.dirty` refuse
/// `no_client` as they do with no window. Daemon-to-client requests over the
/// socket are #797.
pub struct NoClient;

impl ClientRequests for NoClient {
    fn is_attached(&self) -> bool {
        false
    }

    fn send(&self, _request: &AgentRequest) -> Result<(), String> {
        Err("no client attached".to_string())
    }
}

/// Refuses every capture. Capture through a connected client is #797.
pub struct NoCapture;

impl WebviewCapture for NoCapture {
    fn capture(
        &self,
        _rect: Rect,
        _scale: f64,
        _done: Box<dyn FnOnce(Result<Shot, String>) + Send>,
    ) -> Result<(), String> {
        Err("no client attached to capture from".to_string())
    }
}
