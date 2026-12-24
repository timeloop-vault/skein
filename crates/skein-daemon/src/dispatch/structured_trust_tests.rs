//! Dispatcher tests for `structured.folderTrust` and `folderTrustAccept`
//! (#1120), and the fixture the remote scope's trust tests share. Claude's
//! config, the home directory and the adapter all point into a temp dir, so
//! nothing of the user's is read and no process is started: an accept stores
//! its row and then fails to find the adapter (`start_failed`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use skein_proto::folder_trust::{FolderTrustReport, FolderTrustState};
use skein_proto::request::StructuredRequest;
use skein_proto::rooms::Room;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::{test_dispatcher, test_dispatcher_with_root};
use super::{ClientStream, Dispatcher, RequestContext};
use crate::spawn_settings::EnvVar;
use crate::stream_sink::StreamSink;

pub(super) struct Fx {
    _tmp: TempDir,
    /// The temp dir, resolved.
    pub base: PathBuf,
    pub d: Arc<Dispatcher>,
}

impl Fx {
    /// A dispatcher with no workspace root.
    pub fn new() -> Self {
        Self::build(None)
    }

    /// A dispatcher whose workspace root is `base/<root>`, created here.
    pub fn with_root(root: &str) -> Self {
        Self::build(Some(root))
    }

    fn build(root: Option<&str>) -> Self {
        let tmp = TempDir::new().unwrap();
        let base = dunce::canonicalize(tmp.path()).unwrap();
        let data = base.join("data");
        let d = if let Some(root) = root {
            let root = base.join(root);
            std::fs::create_dir_all(&root).unwrap();
            test_dispatcher_with_root(&data, &root)
        } else {
            test_dispatcher(&data)
        };
        d.harness_runner.set_inspection_ceiling(base.clone());
        let home = base.join("home");
        let config = base.join("claude-config");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        {
            let mut settings = d.spawn_env.settings.write();
            for (key, value) in [
                ("CLAUDE_CONFIG_DIR", &config),
                ("HOME", &home),
                ("USERPROFILE", &home),
            ] {
                settings.extra_env.push(EnvVar {
                    key: key.to_owned(),
                    value: s(value),
                });
            }
            settings.structured_adapter_path = Some(s(&base.join("no-adapter")));
        }
        Self { _tmp: tmp, base, d }
    }

    /// `base/<rel>`, created.
    pub fn dir(&self, rel: &str) -> PathBuf {
        let p = self.base.join(rel);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// Room `r1` in `room_cwd` with a structured claude `hs` (its own folder
    /// `harness_cwd`, if any) and a PTY claude `hp`; in memory and in the db,
    /// which is where the remote scope reads room folders.
    pub fn seed(&self, room_cwd: &Path, harness_cwd: Option<&Path>) {
        let harness = |id: &str| {
            json!({"id": id, "kind": "claude", "name": id, "status": "idle",
                   "model": "", "tokens": "0"})
        };
        let mut structured = harness("hs");
        structured["frontEnd"] = json!("structured");
        if let Some(cwd) = harness_cwd {
            structured["cwd"] = json!(s(cwd));
        }
        let room: Room = serde_json::from_value(json!({
            "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
            "activeHarnessId": "hs", "cwd": s(room_cwd),
            "harnesses": [structured, harness("hp")],
        }))
        .unwrap();
        self.d.db.save_all(std::slice::from_ref(&room)).unwrap();
        self.d.rooms.fill(vec![room]).unwrap();
    }

    pub async fn local(&self, request: Request) -> Response {
        self.d.dispatch(request, None).await
    }

    pub async fn remote(&self, request: Request) -> Response {
        self.d
            .dispatch_with(
                RequestContext::remote(None, "dev1".to_owned()),
                request,
                None,
            )
            .await
    }

    /// `(folder, origin)` of every stored yes.
    pub fn rows(&self) -> Vec<(String, String)> {
        self.d
            .db
            .folder_trust_list()
            .unwrap()
            .into_iter()
            .map(|r| (r.folder, r.origin))
            .collect()
    }
}

pub(super) fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub(super) fn trust(harness: &str) -> Request {
    Request::Structured(StructuredRequest::FolderTrust {
        harness_id: harness.into(),
    })
}

pub(super) fn accept(harness: &str, token: &str) -> Request {
    Request::Structured(StructuredRequest::FolderTrustAccept {
        harness_id: harness.into(),
        token: token.into(),
    })
}

pub(super) fn report(r: Response) -> FolderTrustReport {
    match r.unwrap() {
        Reply::Json(v) => serde_json::from_value(v).unwrap(),
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

/// A seeded fixture over an untrusted plain folder.
fn untrusted() -> (Fx, PathBuf) {
    let fx = Fx::new();
    let proj = fx.dir("proj");
    fx.seed(&proj, None);
    (fx, proj)
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_trust_replies_an_untrusted_report_with_a_token() {
    let (fx, proj) = untrusted();
    let r = report(fx.local(trust("hs")).await);
    assert_eq!(r.state, FolderTrustState::Untrusted);
    assert_eq!(r.trusted_by, None);
    assert_eq!(r.folder, s(&proj).replace('\\', "/"));
    assert_ne!(r.token, "");
    assert_eq!(fx.rows(), [], "asking stores nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_accept_stores_a_local_row() {
    let (fx, _proj) = untrusted();
    let shown = report(fx.local(trust("hs")).await);
    // The yes is stored before the start, which finds no adapter here.
    let err = fx.local(accept("hs", &shown.token)).await.unwrap_err();
    assert!(err.starts_with("start_failed: "), "{err}");
    assert_eq!(fx.rows(), [(shown.folder, "local".to_owned())]);
    let after = report(fx.local(trust("hs")).await);
    assert_eq!(after.state, FolderTrustState::Trusted);
    assert_eq!(after.trusted_by.as_deref(), Some("skein"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_accept_stores_a_remote_row() {
    let fx = Fx::with_root("ws");
    let proj = fx.dir("ws/proj");
    fx.seed(&proj, None);
    let shown = report(fx.remote(trust("hs")).await);
    let err = fx.remote(accept("hs", &shown.token)).await.unwrap_err();
    assert!(err.starts_with("start_failed: "), "{err}");
    assert_eq!(fx.rows(), [(shown.folder, "remote".to_owned())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_carry_their_codes_and_store_nothing() {
    let (fx, _proj) = untrusted();
    for (request, code) in [
        (trust("ghost"), "unknown_harness: "),
        (accept("ghost", "t"), "unknown_harness: "),
        (trust("hp"), "not_structured: "),
        (accept("hp", "t"), "not_structured: "),
        (accept("hs", "not-the-token"), "changed: "),
        (accept("hs", ""), "changed: "),
    ] {
        let err = fx.local(request).await.unwrap_err();
        assert!(err.starts_with(code), "{code}: {err}");
    }
    assert_eq!(fx.rows(), []);
}

struct UnitSink;

impl StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn neither_request_takes_a_stream() {
    let (fx, _proj) = untrusted();
    let shown = report(fx.local(trust("hs")).await);
    for (request, name) in [
        (trust("hs"), "structured.folderTrust"),
        (accept("hs", &shown.token), "structured.folderTrustAccept"),
    ] {
        let stream = ClientStream::Unit(Box::new(UnitSink));
        let err = fx.d.dispatch(request, Some(stream)).await.unwrap_err();
        assert_eq!(err, format!("{name} does not take a stream"));
    }
    assert_eq!(fx.rows(), [], "the refused accept stored nothing");
}

#[test]
fn both_requests_can_yield() {
    assert!(Dispatcher::yields(&trust("hs")));
    assert!(Dispatcher::yields(&accept("hs", "t")));
}
