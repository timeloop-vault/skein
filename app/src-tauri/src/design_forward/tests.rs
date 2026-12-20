//! The tunnel over a real loopback listener, with a fake daemon behind it.

use std::sync::Arc;

use parking_lot::Mutex;
use skein_proto::design_fetch::{DESIGN_FETCH_CHUNK, DesignFetchMeta, encode_design_fetch};
use skein_proto::request::DesignRequest;

use super::DesignForward;
use super::serve::{Backend, MAX_BODY, serve};
use super::tokens::Tokens;

const REMOTE: &str = "remote-1";
const LOCAL: &str = "local-1";
const ROOM: &str = "room-1";

/// One page of `body` at `offset`, the way the daemon encodes it.
fn page(body: &[u8], offset: u64, digest: &str, status: u16, ct: Option<&str>) -> Vec<u8> {
    let start = usize::try_from(offset).unwrap().min(body.len());
    let end = (start + DESIGN_FETCH_CHUNK).min(body.len());
    let meta = DesignFetchMeta {
        status,
        content_type: ct.map(str::to_owned),
        total_len: body.len() as u64,
        offset,
        digest: digest.to_owned(),
    };
    encode_design_fetch(&meta, &body[start..end])
}

type Script = Box<dyn Fn(usize, u64) -> Result<Vec<u8>, String> + Send + Sync>;

/// A daemon set with one remote and one local daemon; `script(call number,
/// offset)` answers each fetch.
struct Fake {
    calls: Mutex<Vec<(String, DesignRequest)>>,
    script: Script,
}

impl Backend for Arc<Fake> {
    fn is_remote(&self, daemon_id: &str) -> bool {
        daemon_id == REMOTE
    }

    fn fetch(
        &self,
        daemon_id: &str,
        request: DesignRequest,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send {
        let DesignRequest::Fetch { offset, .. } = &request else {
            return std::future::ready(Err("not a fetch".to_owned()));
        };
        let offset = *offset;
        let n = {
            let mut calls = self.calls.lock();
            calls.push((daemon_id.to_owned(), request));
            calls.len() - 1
        };
        std::future::ready((self.script)(n, offset))
    }
}

struct Rig {
    port: u16,
    token: String,
    local_token: String,
    fake: Arc<Fake>,
    client: reqwest::Client,
}

impl Rig {
    async fn new(script: Script) -> Self {
        crate::install_rustls_provider();
        let fake = Arc::new(Fake {
            calls: Mutex::new(Vec::new()),
            script,
        });
        let tokens = Arc::new(Tokens::default());
        let token = tokens.mint(REMOTE, ROOM);
        let local_token = tokens.mint(LOCAL, ROOM);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(serve(listener, tokens, Arc::clone(&fake)));
        Self {
            port,
            token,
            local_token,
            fake,
            client: reqwest::Client::new(),
        }
    }

    fn url(&self, token: &str, path: &str) -> String {
        format!("http://127.0.0.1:{}/preview/{token}/{path}", self.port)
    }

    async fn get(&self, token: &str, path: &str) -> reqwest::Response {
        self.client.get(self.url(token, path)).send().await.unwrap()
    }

    fn fetches(&self) -> usize {
        self.fake.calls.lock().len()
    }

    fn offsets(&self) -> Vec<u64> {
        self.fake
            .calls
            .lock()
            .iter()
            .map(|(_, r)| match r {
                DesignRequest::Fetch { offset, .. } => *offset,
                _ => unreachable!(),
            })
            .collect()
    }
}

fn serving(body: Vec<u8>, ct: &'static str) -> Script {
    Box::new(move |_, offset| Ok(page(&body, offset, "d", 200, Some(ct))))
}

fn assert_standard_headers(res: &reqwest::Response) {
    let h = res.headers();
    assert_eq!(h["cache-control"], "no-store");
    assert_eq!(h["access-control-allow-origin"], "*");
    assert_eq!(h["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn a_small_file_round_trips_with_its_type_and_the_standard_headers() {
    let rig = Rig::new(serving(b"hello".to_vec(), "text/plain; charset=utf-8")).await;
    let res = rig.get(&rig.token, "a/b.txt?v=1&dpr=2").await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "text/plain; charset=utf-8");
    assert_standard_headers(&res);
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"hello");
    // The room, the decoded path and the raw query went to the right daemon.
    let calls = rig.fake.calls.lock();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, REMOTE);
    let DesignRequest::Fetch {
        room_id,
        path,
        query,
        offset,
    } = &calls[0].1
    else {
        panic!("not a fetch");
    };
    assert_eq!(room_id, ROOM);
    assert_eq!(path, "a/b.txt");
    assert_eq!(query.as_deref(), Some("v=1&dpr=2"));
    assert_eq!(*offset, 0);
}

#[tokio::test]
async fn a_percent_encoded_path_is_sent_decoded() {
    let rig = Rig::new(serving(b"x".to_vec(), "text/plain")).await;
    rig.get(&rig.token, "my%20dir/a%2Fb.txt").await;
    let calls = rig.fake.calls.lock();
    let DesignRequest::Fetch { path, .. } = &calls[0].1 else {
        panic!("not a fetch");
    };
    assert_eq!(path, "my dir/a/b.txt");
}

#[tokio::test]
async fn a_large_asset_is_pulled_in_pages_and_arrives_byte_exact() {
    let body: Vec<u8> = (0..(2 * DESIGN_FETCH_CHUNK + DESIGN_FETCH_CHUNK / 2))
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let rig = Rig::new(serving(body.clone(), "application/wasm")).await;
    let res = rig.get(&rig.token, "big.wasm").await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "application/wasm");
    assert_eq!(res.bytes().await.unwrap().as_ref(), body.as_slice());
    let mib = DESIGN_FETCH_CHUNK as u64;
    assert_eq!(rig.offsets(), vec![0, mib, 2 * mib]);
}

#[tokio::test]
async fn a_wrong_host_is_refused_and_asks_nobody() {
    let rig = Rig::new(serving(b"x".to_vec(), "text/plain")).await;
    for host in [
        format!("evil.example:{}", rig.port),
        format!("127.0.0.1:{}", rig.port + 1),
        format!("localhost:{}", rig.port),
        "127.0.0.1".to_owned(),
    ] {
        let res = rig
            .client
            .get(rig.url(&rig.token, "a.txt"))
            .header("Host", &host)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "{host}");
        assert_standard_headers(&res);
    }
    assert_eq!(rig.fetches(), 0);
}

#[tokio::test]
async fn an_unknown_token_or_a_local_daemons_token_is_404_and_asks_nobody() {
    let rig = Rig::new(serving(b"x".to_vec(), "text/plain")).await;
    for token in ["nope", rig.local_token.as_str()] {
        let res = rig.get(token, "a.txt").await;
        assert_eq!(res.status(), 404, "{token}");
        assert_standard_headers(&res);
    }
    assert_eq!(rig.fetches(), 0);
}

#[tokio::test]
async fn the_fallback_and_the_preflight_answer_like_the_daemons_route() {
    let rig = Rig::new(serving(b"x".to_vec(), "text/plain")).await;
    let res = rig
        .client
        .get(format!("http://127.0.0.1:{}/elsewhere", rig.port))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    assert_standard_headers(&res);
    // The empty path does not match the route, as on the daemon.
    assert_eq!(rig.get(&rig.token, "").await.status(), 404);
    let res = rig
        .client
        .request(reqwest::Method::OPTIONS, rig.url(&rig.token, "a.txt"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(
        res.headers()["access-control-allow-methods"],
        "GET, HEAD, OPTIONS"
    );
    assert_eq!(res.headers()["access-control-allow-headers"], "*");
    assert_standard_headers(&res);
    assert_eq!(rig.fetches(), 0);
}

#[tokio::test]
async fn the_daemons_404_for_a_refused_path_passes_through() {
    let rig = Rig::new(Box::new(|_, offset| {
        Ok(page(
            b"",
            offset,
            "d",
            404,
            Some("text/plain; charset=utf-8"),
        ))
    }))
    .await;
    let res = rig.get(&rig.token, "..%2Fsecret").await;
    assert_eq!(res.status(), 404);
    assert_standard_headers(&res);
    assert!(res.bytes().await.unwrap().is_empty());
    assert_eq!(rig.fetches(), 1);
}

#[tokio::test]
async fn a_status_the_host_may_not_send_is_502_and_the_others_pass() {
    for (status, want) in [
        (101, 502),
        (204, 502),
        (304, 502),
        (999, 502),
        (404, 404),
        (413, 413),
    ] {
        let rig = Rig::new(Box::new(move |_, offset| {
            Ok(page(b"body", offset, "d", status, Some("text/plain")))
        }))
        .await;
        let res = rig.get(&rig.token, "a.txt").await;
        assert_eq!(res.status(), want, "host status {status}");
        if want == 502 {
            assert!(res.bytes().await.unwrap().is_empty(), "{status}");
        }
    }
}

fn growing(digest: impl Fn(usize) -> String + Send + Sync + 'static) -> Script {
    let body: Vec<u8> = vec![7; DESIGN_FETCH_CHUNK + 10];
    Box::new(move |n, offset| Ok(page(&body, offset, &digest(n), 200, Some("text/plain"))))
}

#[tokio::test]
async fn a_digest_change_mid_download_restarts_once_and_succeeds() {
    // Call 0 carries digest A, every later one B: the second page differs
    // from the first, so the download restarts and then completes on B.
    let rig = Rig::new(growing(|n| (if n == 0 { "A" } else { "B" }).to_owned())).await;
    let res = rig.get(&rig.token, "a.bin").await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.bytes().await.unwrap().len(), DESIGN_FETCH_CHUNK + 10);
    assert_eq!(
        rig.offsets(),
        vec![0, DESIGN_FETCH_CHUNK as u64, 0, DESIGN_FETCH_CHUNK as u64]
    );
}

#[tokio::test]
async fn a_file_that_changes_every_time_is_502() {
    let rig = Rig::new(growing(|n| format!("d{n}"))).await;
    let res = rig.get(&rig.token, "a.bin").await;
    assert_eq!(res.status(), 502);
    assert_standard_headers(&res);
    assert_eq!(rig.fetches(), 4);
}

#[tokio::test]
async fn a_backend_error_an_oversized_file_and_a_short_page_are_502() {
    let rig = Rig::new(Box::new(|_, _| Err("host disconnected".to_owned()))).await;
    let res = rig.get(&rig.token, "a.txt").await;
    assert_eq!(res.status(), 502);
    assert_standard_headers(&res);
    assert!(res.bytes().await.unwrap().is_empty());

    let rig = Rig::new(Box::new(|_, offset| {
        let meta = DesignFetchMeta {
            status: 200,
            content_type: None,
            total_len: MAX_BODY + 1,
            offset,
            digest: "d".to_owned(),
        };
        Ok(encode_design_fetch(&meta, b"abc"))
    }))
    .await;
    assert_eq!(rig.get(&rig.token, "a.bin").await.status(), 502);
    assert_eq!(rig.fetches(), 1, "no further pages are pulled");

    // An empty page before the declared end.
    let rig = Rig::new(Box::new(|_, offset| {
        let meta = DesignFetchMeta {
            status: 200,
            content_type: None,
            total_len: 10,
            offset,
            digest: "d".to_owned(),
        };
        Ok(encode_design_fetch(
            &meta,
            if offset == 0 { b"abc" } else { b"" },
        ))
    }))
    .await;
    assert_eq!(rig.get(&rig.token, "a.bin").await.status(), 502);

    // More bytes than the declared length.
    let rig = Rig::new(Box::new(|_, offset| {
        let meta = DesignFetchMeta {
            status: 200,
            content_type: None,
            total_len: 2,
            offset,
            digest: "d".to_owned(),
        };
        Ok(encode_design_fetch(&meta, b"abc"))
    }))
    .await;
    assert_eq!(rig.get(&rig.token, "a.bin").await.status(), 502);
}

#[test]
fn tokens_are_stable_per_pair_distinct_across_pairs_and_forgotten_per_daemon() {
    let tokens = Tokens::default();
    let a = tokens.mint("d1", "r1");
    assert_eq!(a, tokens.mint("d1", "r1"));
    assert_eq!(a.len(), 64);
    let b = tokens.mint("d1", "r2");
    let c = tokens.mint("d2", "r1");
    assert!(a != b && a != c && b != c);
    assert_eq!(tokens.lookup(&a), Some(("d1".to_owned(), "r1".to_owned())));
    assert_eq!(tokens.lookup("nope"), None);

    tokens.forget_daemon("d1");
    assert_eq!(tokens.lookup(&a), None);
    assert_eq!(tokens.lookup(&b), None);
    assert_eq!(tokens.lookup(&c), Some(("d2".to_owned(), "r1".to_owned())));
    // A forgotten pair mints anew.
    assert_ne!(tokens.mint("d1", "r1"), a);
}

#[tokio::test]
async fn the_base_url_starts_the_server_once_and_carries_the_pairs_token() {
    crate::install_rustls_provider();
    let fake = Arc::new(Fake {
        calls: Mutex::new(Vec::new()),
        script: serving(b"hello".to_vec(), "text/plain"),
    });
    let forward = DesignForward::default();
    let one = forward
        .base_url(Arc::clone(&fake), REMOTE, ROOM)
        .await
        .unwrap();
    let two = forward
        .base_url(Arc::clone(&fake), REMOTE, ROOM)
        .await
        .unwrap();
    let other = forward
        .base_url(Arc::clone(&fake), REMOTE, "room-2")
        .await
        .unwrap();
    assert_eq!(one, two);
    assert_ne!(one, other);
    assert!(one.starts_with("http://127.0.0.1:") && one.ends_with('/'));
    let res = reqwest::get(format!("{one}index.html")).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"hello");
    forward.forget_daemon(REMOTE);
    let res = reqwest::get(format!("{one}index.html")).await.unwrap();
    assert_eq!(res.status(), 404);
}
