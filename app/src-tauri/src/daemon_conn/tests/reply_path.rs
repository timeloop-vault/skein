//! The whole reply path of a daemon-to-client call with two daemons (#985):
//! each daemon asks over its real socket, the call waits in the real
//! `SocketAgentCalls`, and the answer is a real invoke of the Tauri command
//! `agent_request_complete` on the mock runtime.
//!
//! The production `serve_calls` needs the real runtime's `AppHandle`
//! (`TauriClientRequests`), so a seam stands in for it and files each call
//! through `SocketAgentCalls::insert`, the same way `handle` does. The
//! `skein://agent-request` emit is therefore not covered here.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::wire::ClientCall;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};
use tokio::task::JoinHandle;

use super::fixture::{Hooks, Rig};
use crate::daemon_conn::{CallServer, DaemonSet, DaemonState};
use crate::socket_calls::SocketAgentCalls;
use crate::socket_test_support::wait_until;

const A: &str = "daemon-a";
const B: &str = "daemon-b";
const C: &str = "daemon-c";

type Ask = JoinHandle<Result<Value, String>>;

/// Files every agent call under its daemon, and remembers `(daemon, call id)`.
fn filing(calls: SocketAgentCalls, seen: Arc<Mutex<Vec<(String, String)>>>) -> CallServer {
    Arc::new(move |daemon, mut receiver| {
        let (calls, seen) = (calls.clone(), Arc::clone(&seen));
        tokio::spawn(async move {
            while let Some(incoming) = receiver.recv().await {
                if let ClientCall::Agent { id, .. } = &incoming.call {
                    let id = id.clone();
                    seen.lock().push((daemon.clone(), id.clone()));
                    calls.insert(&daemon, id, incoming);
                }
            }
        });
    })
}

struct World {
    a: Rig,
    b: Rig,
    /// Connected but never added to the set: its id resolves to nothing.
    c: Rig,
    set: DaemonSet,
    seen: Arc<Mutex<Vec<(String, String)>>>,
    app: tauri::App<tauri::test::MockRuntime>,
}

async fn world() -> World {
    let calls = SocketAgentCalls::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let hooks = || Hooks {
        serve_calls: Some(filing(calls.clone(), Arc::clone(&seen))),
        ..Hooks::default()
    };
    let a = Rig::local_with(hooks());
    // Local-kind stand-ins for second and third daemons that ARE served
    // calls: a real remote never is, which this test is not about.
    let b = Rig::local_with(hooks());
    let c = Rig::local_with(hooks());
    a.bring_daemon_up_named(A);
    b.bring_daemon_up_named(B);
    c.bring_daemon_up_named(C);
    let set = DaemonSet::new(a.sup.clone());
    set.add_remote(B.to_owned(), b.sup.clone());
    for rig in [&a, &b, &c] {
        assert!(matches!(
            rig.sup.connect_or_start().await,
            DaemonState::Connected { .. }
        ));
    }
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            crate::agent_api::commands::agent_request_complete
        ])
        .manage(set.clone())
        .manage(calls.clone())
        .build(mock_context(noop_assets()))
        .unwrap();
    World {
        a,
        b,
        c,
        set,
        seen,
        app,
    }
}

impl World {
    fn window(&self) -> WebviewWindow<tauri::test::MockRuntime> {
        WebviewWindowBuilder::new(&self.app, "main", tauri::WebviewUrl::default())
            .build()
            .unwrap()
    }

    /// Has `rig`'s daemon ask, and returns the call id once it is filed.
    async fn ask(&self, rig: &Rig, daemon: &str) -> (Ask, String) {
        let before = self.filed(daemon).len();
        let ask = rig.daemon_ask("files.dirty", &json!({ "roomId": "r" }));
        wait_until("the call to be filed", || self.filed(daemon).len() > before).await;
        let id = self.filed(daemon).pop().unwrap();
        (ask, id)
    }

    fn filed(&self, daemon: &str) -> Vec<String> {
        let seen = self.seen.lock();
        seen.iter()
            .filter(|(d, _)| d == daemon)
            .map(|(_, id)| id.clone())
            .collect()
    }
}

fn complete(
    webview: &WebviewWindow<tauri::test::MockRuntime>,
    id: &str,
    daemon: Option<&str>,
    ok: &Value,
) -> Result<Value, String> {
    let mut body = json!({ "id": id, "ok": ok });
    if let Some(daemon) = daemon {
        body["daemon"] = json!(daemon);
    }
    let request = InvokeRequest {
        cmd: "agent_request_complete".into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        // Tauri's local origin is http://tauri.localhost on Windows and tauri://localhost
        // elsewhere; any other url is a remote origin the ACL refuses.
        url: if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .unwrap(),
        body: InvokeBody::Json(body),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(webview, request)
        .map(|b| b.deserialize::<Value>().unwrap())
        .map_err(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned))
}

async fn answer(ask: Ask) -> Value {
    ask.await.unwrap().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn each_daemons_call_is_answered_on_its_own_connection() {
    let w = world().await;
    let webview = w.window();
    let (ask_a, id_a) = w.ask(&w.a, A).await;
    let (ask_b, id_b) = w.ask(&w.b, B).await;
    assert_ne!(id_a, id_b);

    complete(&webview, &id_b, Some(B), &json!("for-b")).unwrap();
    assert_eq!(answer(ask_b).await, json!("for-b"));
    assert!(!ask_a.is_finished(), "A's call must stay pending");
    complete(&webview, &id_a, Some(A), &json!("for-a")).unwrap();
    assert_eq!(answer(ask_a).await, json!("for-a"));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_daemon_argument_answers_the_local_daemon() {
    let w = world().await;
    let webview = w.window();
    let (ask_a, id_a) = w.ask(&w.a, A).await;
    let (ask_b, _id_b) = w.ask(&w.b, B).await;

    complete(&webview, &id_a, None, &json!("local")).unwrap();

    assert_eq!(answer(ask_a).await, json!("local"));
    assert!(!ask_b.is_finished(), "B's call must stay pending");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_of_a_daemon_the_set_no_longer_resolves_is_still_answered() {
    let w = world().await;
    let webview = w.window();
    assert_eq!(
        w.set.resolve(Some(C)).err().as_deref(),
        Some("unknown daemon daemon-c")
    );
    let (ask_c, id_c) = w.ask(&w.c, C).await;

    complete(&webview, &id_c, Some(C), &json!("for-c")).unwrap();

    assert_eq!(answer(ask_c).await, json!("for-c"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_daemon_with_no_pending_call_is_rejected() {
    let w = world().await;
    let webview = w.window();

    assert_eq!(
        complete(&webview, "no-such-call", Some("nobody"), &json!(1)),
        Err("unknown daemon nobody".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_naming_the_wrong_daemon_is_not_delivered_to_the_asker() {
    let w = world().await;
    let webview = w.window();
    let (ask_b, id_b) = w.ask(&w.b, B).await;

    // B's call id, but A named: nothing of A's has that id, so the reply
    // goes over A's link (which the fake answers) and B's call waits on.
    assert!(complete(&webview, &id_b, Some(A), &json!("misrouted")).is_ok());
    assert!(!ask_b.is_finished(), "B must not get a reply meant for A");

    complete(&webview, &id_b, Some(B), &json!("right")).unwrap();
    assert_eq!(answer(ask_b).await, json!("right"));
}
