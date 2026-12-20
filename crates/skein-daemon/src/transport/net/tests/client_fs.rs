//! The terminal path requests (#991) from a real `skein_client::Client` over
//! TLS and WebSocket into the real dispatcher: the Remote-origin path rules
//! applied end to end, with a stored room whose folder is a temp dir.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use skein_client::Client;
use skein_proto::request::FsRequest;
use skein_proto::wire::{ClientKind, Endpoint, Hello, RemoteEndpoint};
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::support::{Net, RemoteLink, start_with};
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

const WAIT: Duration = Duration::from_secs(10);

struct Fixture {
    _tmp: tempfile::TempDir,
    room: PathBuf,
    outside: PathBuf,
    /// Held so the listener lives as long as the test.
    _net: Net,
    client: Client,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

async fn fixture() -> Fixture {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let workspace = base.join("ws");
    let room = workspace.join("proj");
    let outside = base.join("outside");
    std::fs::create_dir_all(room.join("sub")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(room.join("sub").join("a.txt"), "a").unwrap();
    std::fs::write(outside.join("secret.txt"), "s").unwrap();

    let dispatcher =
        crate::dispatch::test_support::test_dispatcher_with_root(&base.join("data"), &workspace);
    // The room is stored in the daemon's database, as the scope reads it.
    let stored = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": s(&room)
    }))
    .unwrap();
    dispatcher.db.save_all(&[stored]).unwrap();

    let handler = Arc::new(InProcessLink::new(dispatcher));
    let placeholder = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!(null)))));
    let net = start_with(handler, placeholder, NetLimits::default()).await;
    let (_, token) = net.pair();
    let endpoint = Endpoint::Remote(RemoteEndpoint {
        addr: net.host_port(),
        key_hash: net.key_hash.clone(),
        token,
    });
    let client = tokio::time::timeout(
        WAIT,
        Client::connect(&endpoint, Hello::new(ClientKind::App, vec![])),
    )
    .await
    .expect("connect did not finish in time")
    .unwrap_or_else(|e| panic!("connect failed: {e}"));
    Fixture {
        _tmp: tmp,
        room,
        outside,
        _net: net,
        client,
    }
}

async fn ask(f: &Fixture, request: FsRequest) -> Result<Reply, String> {
    tokio::time::timeout(WAIT, f.client.request(Request::Fs(request)))
        .await
        .expect("no answer in time")
}

fn json_of(answer: Result<Reply, String>) -> Value {
    match answer {
        Ok(Reply::Json(v)) => v,
        other => panic!("not a json answer: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_paths_links_only_what_is_inside_the_room() {
    let f = fixture().await;
    // From `ws/proj`, two levels up is the base that holds `outside`.
    let climbing = "../../outside/secret.txt".to_owned();
    let answer = ask(
        &f,
        FsRequest::ResolvePaths {
            cwd: s(&f.room),
            candidates: vec![
                "sub/a.txt".into(),
                s(&f.outside.join("secret.txt")),
                "missing.txt".into(),
                climbing,
            ],
        },
    )
    .await;
    let v = json_of(answer);
    let items = v.as_array().expect("an array");
    assert_eq!(items.len(), 4, "{v}");
    let first = items[0].as_str().expect("the inside file resolves");
    assert!(first.replace('\\', "/").ends_with("sub/a.txt"), "{first}");
    assert_eq!(items[1..], [Value::Null, Value::Null, Value::Null], "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn path_in_room_answers_the_relative_path() {
    let f = fixture().await;
    let answer = ask(
        &f,
        FsRequest::PathInRoom {
            root: s(&f.room),
            path: s(&f.room.join("sub").join("a.txt")),
        },
    )
    .await;
    assert_eq!(json_of(answer), json!("sub/a.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_paths_with_a_cwd_outside_every_room_is_refused_by_the_gate() {
    let f = fixture().await;
    let answer = ask(
        &f,
        FsRequest::ResolvePaths {
            cwd: s(&f.outside),
            candidates: vec!["secret.txt".into()],
        },
    )
    .await;
    assert_eq!(answer, Err("outside_remote_scope".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_in_room_with_a_path_outside_every_room_is_refused_by_the_gate() {
    let f = fixture().await;
    let answer = ask(
        &f,
        FsRequest::PathInRoom {
            root: s(&f.room),
            path: s(&f.outside.join("secret.txt")),
        },
    )
    .await;
    assert_eq!(answer, Err("outside_remote_scope".to_owned()));
}
