//! Answering the daemon's calls when the app is a socket client (#797).
//!
//! Over the socket the daemon asks the app two things it cannot answer
//! itself: an agent request for the webview (a `design.*` verb, `files.dirty`)
//! and a screenshot. `serve_calls` receives them from the connection and
//! reuses the in-process seams, `TauriClientRequests` (emit
//! `AGENT_REQUEST_EVENT`) and `TauriWebviewCapture`. The webview answers an
//! agent request through `agent_request_complete` as always; that command
//! finds the socket call waiting in [`SocketAgentCalls`] and answers it,
//! otherwise it forwards over the link as before.
//!
//! Since #985 there is one call stream per connected daemon: calls are keyed
//! by the daemon's id as well as the call id (two daemons may use the same
//! one), and the event names the daemon so the answer finds its way back.
//!
//! The app is a socket client of skeind (#800), so this is the only path the
//! daemon's calls take to the webview.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;
use skein_client::{CallReceiver, IncomingCall};
use skein_proto::wire::{CLIENT_NO_WINDOW, Capability, CaptureRect, ClientCall, ClientKind, Hello};
use skein_proto::{Reply, Response};

use crate::agent_api::client::{ClientRequests, Rect, WebviewCapture};
use crate::agent_api::state::AgentRequest;
use crate::tauri_client::{TauriClientRequests, TauriWebviewCapture};

/// How long a socket call waits for the webview's answer. The daemon's
/// longest agent-request timeout is 10 s (`OPEN_ENTRY_TIMEOUT`,
/// `SHOW_ELEMENT_TIMEOUT`, `SET_DEVICE_TIMEOUT` in `verbs/design.rs`; the
/// design pane's 60 s `DESIGN_CONTROL_WINDOW` is a lease, not a timeout), so
/// 30 s lets every ask give up first and only reaps what the webview never
/// answered.
const CALL_TTL: Duration = Duration::from_secs(30);

/// How often `serve_calls` reaps expired calls.
const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// What the app announces when it connects to skeind: a webview that answers
/// the design verbs and the unsaved-buffers question, and can be captured.
pub(crate) fn app_hello() -> Hello {
    Hello::new(
        ClientKind::App,
        vec![
            Capability::Design,
            Capability::Capture,
            Capability::FilesDirty,
        ],
    )
}

/// Entries by key, each with the instant it expires.
struct Pending<K, T> {
    ttl: Duration,
    entries: HashMap<K, (T, Instant)>,
}

impl<K: Eq + Hash, T> Pending<K, T> {
    fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: HashMap::new(),
        }
    }

    /// Drops (and so, for an `IncomingCall`, answers with an error) every
    /// entry due at `now`.
    fn sweep(&mut self, now: Instant) {
        self.entries.retain(|_, (_, deadline)| *deadline > now);
    }

    fn insert(&mut self, key: K, value: T, now: Instant) {
        self.sweep(now);
        self.entries.insert(key, (value, now + self.ttl));
    }

    fn take(&mut self, key: &K, now: Instant) -> Option<T> {
        self.sweep(now);
        self.entries.remove(key).map(|(value, _)| value)
    }
}

/// The agent calls the webview has been asked and has not answered yet,
/// by the asking daemon's id and the agent-request id. Managed in
/// `setup/connect.rs`.
#[derive(Clone)]
pub(crate) struct SocketAgentCalls(Arc<Mutex<Pending<(String, String), IncomingCall>>>);

impl SocketAgentCalls {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(Pending::new(CALL_TTL))))
    }

    pub(crate) fn insert(&self, daemon: &str, id: String, call: IncomingCall) {
        self.0
            .lock()
            .insert((daemon.to_owned(), id), call, Instant::now());
    }

    /// The waiting call for `id` from `daemon`, if this client got that
    /// request over the socket (and it has not expired).
    pub(crate) fn take(&self, daemon: &str, id: &str) -> Option<IncomingCall> {
        self.0
            .lock()
            .take(&(daemon.to_owned(), id.to_owned()), Instant::now())
    }

    fn sweep(&self) {
        self.0.lock().sweep(Instant::now());
    }
}

/// The webview's answer as the daemon's reply. An error wins over `ok`, and
/// no `ok` is JSON `null` (the answer to "done", not a value).
pub(crate) fn completion(ok: Option<Value>, error: Option<String>) -> Response {
    match error {
        Some(e) => Err(e),
        None => Ok(Reply::Json(ok.unwrap_or(Value::Null))),
    }
}

/// The refusal of a `ClientCall::Peer` (#1107): the app is no peer daemon and
/// never answers one, with a window or without.
const PEER_REFUSED: &str = "peer_scope";

/// What to do with a call, decided without Tauri.
#[derive(Debug)]
enum Plan {
    /// Remember the call under `request.id`, then emit `request`.
    Emit(AgentRequest),
    Capture(Rect, f64),
    Refuse(&'static str),
}

fn plan(call: &ClientCall, attached: bool) -> Plan {
    match call {
        ClientCall::Agent { id, kind, args } => {
            if attached {
                Plan::Emit(AgentRequest {
                    id: id.clone(),
                    kind: kind.clone(),
                    args: args.clone(),
                })
            } else {
                Plan::Refuse(CLIENT_NO_WINDOW)
            }
        }
        ClientCall::Capture { rect, scale } => Plan::Capture(rect_of(*rect), *scale),
        ClientCall::Peer { .. } => Plan::Refuse(PEER_REFUSED),
    }
}

fn rect_of(r: CaptureRect) -> Rect {
    Rect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    }
}

/// Answers the calls of `daemon` until the connection closes.
pub(crate) async fn serve_calls(
    daemon: String,
    mut receiver: CallReceiver,
    requests: Arc<TauriClientRequests>,
    capture: Arc<TauriWebviewCapture>,
    calls: SocketAgentCalls,
) {
    let mut sweep = tokio::time::interval(SWEEP_EVERY);
    loop {
        tokio::select! {
            incoming = receiver.recv() => {
                let Some(incoming) = incoming else { break };
                handle(&daemon, incoming, &requests, &*capture, &calls);
            }
            _ = sweep.tick() => calls.sweep(),
        }
    }
}

fn handle(
    daemon: &str,
    incoming: IncomingCall,
    requests: &TauriClientRequests,
    capture: &dyn WebviewCapture,
    calls: &SocketAgentCalls,
) {
    match plan(&incoming.call, requests.is_attached()) {
        Plan::Refuse(why) => incoming.reply(Err(why.to_owned())),
        Plan::Emit(request) => {
            let id = request.id.clone();
            calls.insert(daemon, id.clone(), incoming);
            if let Err(e) = requests.send_for(daemon, &request)
                && let Some(call) = calls.take(daemon, &id)
            {
                call.reply(Err(e));
            }
        }
        Plan::Capture(rect, scale) => {
            // `done` owns the call; a capture that cannot start never calls
            // it, so the start-failure path takes it back from the same slot.
            let slot = Arc::new(Mutex::new(Some(incoming)));
            let in_done = Arc::clone(&slot);
            let done = Box::new(
                move |result: Result<crate::agent_api::client::Shot, String>| {
                    if let Some(call) = in_done.lock().take() {
                        call.reply(result.map(|shot| Reply::Bytes(shot.png)));
                    }
                },
            );
            if let Err(e) = capture.capture(rect, scale, done)
                && let Some(call) = slot.lock().take()
            {
                call.reply(Err(e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn agent(id: &str) -> ClientCall {
        ClientCall::Agent {
            id: id.to_owned(),
            kind: "design.panes".to_owned(),
            args: json!({ "roomId": "r" }),
        }
    }

    #[test]
    fn registry_takes_once_and_expires() {
        let mut p = Pending::new(Duration::from_secs(30));
        let t0 = Instant::now();
        p.insert("a", 1, t0);
        p.insert("b", 2, t0 + Duration::from_secs(20));
        assert_eq!(p.take(&"a", t0 + Duration::from_secs(10)), Some(1));
        assert_eq!(p.take(&"a", t0 + Duration::from_secs(11)), None);
        // b is due at t0 + 50 s: alive at +49, gone at +50.
        let mut q = Pending::new(Duration::from_secs(30));
        q.insert("b", 2, t0 + Duration::from_secs(20));
        assert_eq!(q.take(&"b", t0 + Duration::from_secs(49)), Some(2));
        q.insert("b", 2, t0 + Duration::from_secs(20));
        assert_eq!(q.take(&"b", t0 + Duration::from_secs(50)), None);
    }

    #[test]
    fn the_same_call_id_of_two_daemons_does_not_collide() {
        let mut p = Pending::new(Duration::from_secs(30));
        let t0 = Instant::now();
        let key = |daemon: &str| (daemon.to_owned(), "c1".to_owned());
        p.insert(key("d1"), 1, t0);
        p.insert(key("d2"), 2, t0);
        assert_eq!(p.take(&key("d2"), t0), Some(2));
        assert_eq!(p.take(&key("d2"), t0), None);
        assert_eq!(p.take(&key("d1"), t0), Some(1));
    }

    #[test]
    fn sweep_drops_only_the_due_entries() {
        let mut p = Pending::new(Duration::from_secs(30));
        let t0 = Instant::now();
        p.insert("old", 1, t0);
        p.insert("new", 2, t0 + Duration::from_secs(25));
        p.sweep(t0 + Duration::from_secs(31));
        assert_eq!(p.entries.len(), 1);
        assert!(p.entries.contains_key("new"));
    }

    #[test]
    fn completion_error_wins_and_none_is_null() {
        assert_eq!(
            completion(Some(json!(1)), Some("boom".into())),
            Err("boom".to_owned())
        );
        assert_eq!(
            completion(None, Some("boom".into())),
            Err("boom".to_owned())
        );
        assert_eq!(completion(Some(json!(1)), None), Ok(Reply::Json(json!(1))));
        assert_eq!(completion(None, None), Ok(Reply::Json(Value::Null)));
    }

    #[test]
    fn agent_call_is_emitted_as_the_same_request() {
        let Plan::Emit(request) = plan(&agent("x1"), true) else {
            panic!("expected an emit");
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({ "id": "x1", "kind": "design.panes", "args": { "roomId": "r" } })
        );
    }

    #[test]
    fn agent_call_without_a_window_is_refused() {
        assert!(matches!(
            plan(&agent("x1"), false),
            Plan::Refuse(CLIENT_NO_WINDOW)
        ));
    }

    /// #1107: the app is no peer daemon, window or not.
    #[test]
    fn peer_call_is_refused_with_and_without_a_window() {
        let call = ClientCall::Peer {
            request: skein_proto::request::PeerRequest::ListRooms {},
        };
        for attached in [true, false] {
            assert!(
                matches!(plan(&call, attached), Plan::Refuse("peer_scope")),
                "attached: {attached}"
            );
        }
    }

    #[test]
    fn capture_call_maps_rect_and_scale() {
        let call = ClientCall::Capture {
            rect: CaptureRect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            scale: 2.0,
        };
        // A capture needs no window check here: the capture itself fails
        // when the main window is gone.
        let Plan::Capture(r, s) = plan(&call, false) else {
            panic!("expected a capture");
        };
        assert_eq!((r.x, r.y, r.width, r.height, s), (1.0, 2.0, 3.0, 4.0, 2.0));
    }

    #[test]
    fn app_hello_announces_all_three_capabilities() {
        let hello = app_hello();
        let json = serde_json::to_value(&hello).unwrap();
        let text = json.to_string();
        for cap in ["design", "capture", "filesDirty"] {
            assert!(
                text.to_lowercase().contains(&cap.to_lowercase()),
                "{cap} missing from {text}"
            );
        }
    }
}
