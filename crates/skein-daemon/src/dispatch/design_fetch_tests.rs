//! `design.fetch` through the dispatcher (#992).

use std::sync::Arc;

use serde_json::json;
use skein_proto::design_fetch::{DESIGN_FETCH_CHUNK, DesignFetchMeta, decode_design_fetch};
use skein_proto::request::DesignRequest;
use skein_proto::{Reply, Request};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;

fn with_room(room_dir: &std::path::Path) -> (TempDir, Arc<Dispatcher>) {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": room_dir.to_string_lossy()
    }))
    .unwrap();
    d.db.save_all(&[room]).unwrap();
    (dir, d)
}

async fn fetch(
    d: &Arc<Dispatcher>,
    path: &str,
    query: Option<&str>,
    offset: u64,
) -> Result<(DesignFetchMeta, Vec<u8>), String> {
    let r = d
        .dispatch(
            Request::Design(DesignRequest::Fetch {
                room_id: "r1".into(),
                path: path.into(),
                query: query.map(str::to_owned),
                offset,
            }),
            None,
        )
        .await?;
    let Reply::Bytes(bytes) = r else {
        panic!("not bytes: {r:?}");
    };
    let (meta, body) = decode_design_fetch(&bytes).unwrap();
    Ok((meta, body.to_vec()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_traversal_path_is_a_404_with_an_empty_body() {
    let room = TempDir::new().unwrap();
    let (_db, d) = with_room(room.path());
    for p in ["../x", "a/../../x", "..\\x", "/etc/passwd", "missing.txt"] {
        let (meta, body) = fetch(&d, p, None, 0).await.unwrap();
        assert_eq!(meta.status, 404, "{p}");
        assert!(body.is_empty(), "{p}");
        assert_eq!(meta.total_len, 0, "{p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_comes_back_in_chunks_that_reassemble_exactly() {
    let room = TempDir::new().unwrap();
    let size = DESIGN_FETCH_CHUNK * 5 / 2;
    let data: Vec<u8> = (0..size).map(|i| u8::try_from(i % 251).unwrap()).collect();
    std::fs::write(room.path().join("big.bin"), &data).unwrap();
    let (_db, d) = with_room(room.path());

    let mut got = Vec::new();
    let mut seen = Vec::new();
    while got.len() < size {
        let (meta, body) = fetch(&d, "big.bin", None, got.len() as u64).await.unwrap();
        assert_eq!(meta.status, 200);
        assert_eq!(meta.total_len, size as u64);
        assert_eq!(meta.offset, got.len() as u64);
        assert!(body.len() <= DESIGN_FETCH_CHUNK);
        seen.push(meta.digest);
        got.extend_from_slice(&body);
    }
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|d| *d == seen[0]));
    assert_eq!(got, data);

    // Exactly at the end: an empty chunk, not an error.
    let (meta, body) = fetch(&d, "big.bin", None, size as u64).await.unwrap();
    assert_eq!(meta.status, 200);
    assert_eq!(body, b"");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_room_and_an_offset_past_the_end_are_errors() {
    let room = TempDir::new().unwrap();
    std::fs::write(room.path().join("a.txt"), "abc").unwrap();
    let (_db, d) = with_room(room.path());
    let err = d
        .dispatch(
            Request::Design(DesignRequest::Fetch {
                room_id: "nope".into(),
                path: "a.txt".into(),
                query: None,
                offset: 0,
            }),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(err, "unknown room nope");
    let err = fetch(&d, "a.txt", None, 4).await.unwrap_err();
    assert!(err.contains("past the end"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_html_entry_equals_what_the_loopback_route_serves() {
    crate::tls::install_rustls_provider();
    let room = TempDir::new().unwrap();
    std::fs::write(
        room.path().join("page.html"),
        "<html><head></head><body><script type=\"text/babel\">1</script></body></html>",
    )
    .unwrap();
    let (_db, d) = with_room(room.path());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(crate::design::serve(listener, Arc::clone(&d.preview)));
    let token = d.preview.mint("r1");

    for query in [None, Some("v=1&dpr=2")] {
        let url = match query {
            Some(q) => format!("http://127.0.0.1:{port}/preview/{token}/page.html?{q}"),
            None => format!("http://127.0.0.1:{port}/preview/{token}/page.html"),
        };
        let http = reqwest::get(&url).await.unwrap();
        let ctype = http.headers()["content-type"].to_str().unwrap().to_owned();
        let want = http.bytes().await.unwrap();
        let (meta, body) = fetch(&d, "page.html", query, 0).await.unwrap();
        assert_eq!(meta.status, 200);
        assert_eq!(meta.content_type.as_deref(), Some(ctype.as_str()));
        assert_eq!(meta.total_len, want.len() as u64);
        assert_eq!(body, want.to_vec());
    }
}
