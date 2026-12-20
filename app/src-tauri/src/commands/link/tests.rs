//! `DaemonArg` through Tauri's mock runtime (#985): the extractor is the one
//! place all daemon-bound commands share, and it is reached only by a real
//! invoke, so these tests send one.

use std::sync::Arc;

use serde_json::json;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

use super::{DaemonArg, call_json};
use crate::daemon_conn::{ChildWatch, DaemonProcess, DaemonSet, Launcher, Seams, Supervisor};
use crate::socket_test_support::{NoEvents, read_request};

struct Inert;

impl Launcher for Inert {
    fn start_daemon(&self) -> Result<ChildWatch, String> {
        Err("not used".to_owned())
    }
    fn start_tray(&self) -> Result<(), String> {
        Ok(())
    }
}

impl DaemonProcess for Inert {
    fn end_daemon(&self) -> Result<(), String> {
        Ok(())
    }
}

fn supervisor(runtime: &tokio::runtime::Runtime) -> Supervisor {
    let seams = Seams {
        launcher: Arc::new(Inert),
        process: Arc::new(Inert),
        emit: Arc::new(|_| {}),
        events: Arc::new(NoEvents),
        serve_calls: Arc::new(|_daemon, _receiver| {}),
    };
    Supervisor::unavailable(
        "test".to_owned(),
        runtime.handle().clone(),
        seams,
        Arc::default(),
    )
    .0
}

/// Answers `<address of the resolved link>|<what the link said>`.
#[tauri::command]
async fn probe(daemon: DaemonArg) -> Result<String, String> {
    let address = Arc::as_ptr(&*daemon).cast::<()>() as usize;
    let said = call_json(&daemon, read_request()).await.unwrap_err();
    Ok(format!("{address}|{said}"))
}

fn address_of(set: &DaemonSet, id: Option<&str>) -> String {
    let link = set.link(id).unwrap();
    (Arc::as_ptr(&link).cast::<()>() as usize).to_string()
}

fn invoke(
    webview: &WebviewWindow<tauri::test::MockRuntime>,
    body: serde_json::Value,
) -> Result<String, String> {
    let request = InvokeRequest {
        cmd: "probe".into(),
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
        .map(|b| b.deserialize::<String>().unwrap())
        .map_err(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned))
}

fn app(set: Option<&DaemonSet>) -> tauri::App<tauri::test::MockRuntime> {
    let mut builder = mock_builder().invoke_handler(tauri::generate_handler![probe]);
    if let Some(set) = set {
        builder = builder.manage(set.clone());
    }
    builder.build(mock_context(noop_assets())).unwrap()
}

fn window(app: &tauri::App<tauri::test::MockRuntime>) -> WebviewWindow<tauri::test::MockRuntime> {
    WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
        .build()
        .unwrap()
}

#[test]
fn the_daemon_argument_picks_the_daemon_the_invoke_names() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let set = DaemonSet::new(supervisor(&runtime));
    set.add_remote("other".to_owned(), supervisor(&runtime));
    let local = address_of(&set, None);
    let other = address_of(&set, Some("other"));
    assert_ne!(local, other);

    let app = app(Some(&set));
    let webview = window(&app);
    let ran = |body| invoke(&webview, body).unwrap();

    // Absent, null and a known id: the command runs on that daemon's link,
    // which answers "not connected" because nothing is connected.
    for body in [json!({}), json!({ "daemon": null })] {
        let answer = ran(body);
        assert_eq!(answer.split('|').next().unwrap(), local);
        assert!(answer.contains("not connected"), "{answer}");
    }
    let answer = ran(json!({ "daemon": "other" }));
    assert_eq!(answer.split('|').next().unwrap(), other);
    assert!(answer.contains("not connected"), "{answer}");

    // An unknown id rejects the invoke; the command never runs.
    assert_eq!(
        invoke(&webview, json!({ "daemon": "nope" })),
        Err("unknown daemon nope".to_owned())
    );
    // A malformed value is a rejection too.
    let bad = invoke(&webview, json!({ "daemon": 7 })).unwrap_err();
    assert!(bad.contains("invalid `daemon` argument"), "{bad}");
}

#[test]
fn an_unmanaged_daemon_set_rejects_the_invoke() {
    let app = app(None);
    let webview = window(&app);
    assert!(app.try_state::<DaemonSet>().is_none());
    assert_eq!(
        invoke(&webview, json!({})),
        Err("the daemon set is not managed".to_owned())
    );
}
