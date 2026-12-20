//! `design.fetch` (#992) from a real `skein_client::Client` over TLS and
//! WebSocket into the real dispatcher: the Remote-origin path rules applied
//! end to end, with a stored room whose folder is a temp dir.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_client::Client;
use skein_proto::design_fetch::{DESIGN_FETCH_CHUNK, DesignFetchMeta, decode_design_fetch};
use skein_proto::request::DesignRequest;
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
    std::fs::create_dir_all(room.join("sub")).unwrap();
    // Beside the room folder: a leak through `..` would show its bytes.
    std::fs::write(workspace.join("secret.txt"), "TOP SECRET").unwrap();
    std::fs::write(base.join("secret.txt"), "TOP SECRET").unwrap();

    let dispatcher =
        crate::dispatch::test_support::test_dispatcher_with_root(&base.join("data"), &workspace);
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
        _net: net,
        client,
    }
}

async fn fetch(
    f: &Fixture,
    room_id: &str,
    path: &str,
    offset: u64,
) -> Result<(DesignFetchMeta, Vec<u8>), String> {
    let answer = tokio::time::timeout(
        WAIT,
        f.client.request(Request::Design(DesignRequest::Fetch {
            room_id: room_id.into(),
            path: path.into(),
            query: None,
            offset,
        })),
    )
    .await
    .expect("no answer in time")?;
    let Reply::Bytes(bytes) = answer else {
        panic!("not bytes: {answer:?}");
    };
    let (meta, body) = decode_design_fetch(&bytes).unwrap();
    Ok((meta, body.to_vec()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_text_file_comes_back_whole() {
    let f = fixture().await;
    std::fs::write(f.room.join("sub").join("a.txt"), "hello design").unwrap();
    let (meta, body) = fetch(&f, "r1", "sub/a.txt", 0).await.unwrap();
    assert_eq!(meta.status, 200);
    assert!(meta.content_type.is_some());
    assert_eq!(meta.total_len, 12);
    assert_eq!(body, b"hello design");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_is_pulled_in_chunks_by_offset() {
    let f = fixture().await;
    let size = DESIGN_FETCH_CHUNK * 5 / 2;
    let data: Vec<u8> = (0..size).map(|i| u8::try_from(i % 251).unwrap()).collect();
    std::fs::write(f.room.join("big.bin"), &data).unwrap();

    let mut got = Vec::new();
    let mut digests = Vec::new();
    for offset in [0, DESIGN_FETCH_CHUNK, DESIGN_FETCH_CHUNK * 2] {
        let (meta, body) = fetch(&f, "r1", "big.bin", offset as u64).await.unwrap();
        assert_eq!(meta.status, 200);
        assert_eq!(meta.total_len, size as u64);
        assert_eq!(meta.offset, offset as u64);
        assert!(body.len() <= DESIGN_FETCH_CHUNK);
        digests.push(meta.digest);
        got.extend_from_slice(&body);
    }
    assert!(digests.windows(2).all(|w| w[0] == w[1]), "{digests:?}");
    assert_eq!(got, data);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dot_dot_path_is_a_404_with_an_empty_body() {
    let f = fixture().await;
    for p in ["../secret.txt", "sub/../../secret.txt"] {
        let (meta, body) = fetch(&f, "r1", p, 0).await.unwrap();
        assert_eq!(meta.status, 404, "{p}");
        assert!(body.is_empty(), "{p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_room_is_an_error_reply() {
    let f = fixture().await;
    let answer = fetch(&f, "nope", "sub/a.txt", 0).await;
    assert!(answer.is_err(), "{answer:?}");
}
