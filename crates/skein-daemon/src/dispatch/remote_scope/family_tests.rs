//! Rule 1 through `dispatch_with` (#982): one refusal per request family that
//! carries a path, with a path outside the root and outside every room. The
//! gate refuses before any handler runs, so a streaming request needs no
//! stream here, and nothing it would start exists afterwards.

// The helpers take the json! literal at each call site by value.
#![allow(clippy::needless_pass_by_value)]

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use skein_proto::{Request, Response};
use tempfile::TempDir;

use crate::dispatch::test_support::test_dispatcher_with_root;
use crate::dispatch::{Dispatcher, RequestContext};

pub(super) struct Env {
    pub(super) _tmp: TempDir,
    pub(super) root: PathBuf,
    pub(super) outside: PathBuf,
    pub(super) d: std::sync::Arc<Dispatcher>,
}

pub(super) fn env() -> Env {
    let tmp = TempDir::new().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let root = base.join("ws");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let d = test_dispatcher_with_root(&base.join("data"), &root);
    Env {
        _tmp: tmp,
        root,
        outside,
        d,
    }
}

pub(super) fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub(super) fn request(v: Value) -> Request {
    serde_json::from_value(v).unwrap_or_else(|e| panic!("bad request: {e}"))
}

pub(super) async fn remote(d: &std::sync::Arc<Dispatcher>, v: Value) -> Response {
    d.dispatch_with(
        RequestContext::remote(Some(1), "dev".into()),
        request(v),
        None,
    )
    .await
}

pub(super) async fn local(d: &std::sync::Arc<Dispatcher>, v: Value) -> Response {
    d.dispatch_with(RequestContext::local(Some(1)), request(v), None)
        .await
}

fn fs_req(ty: &str, extra: Value) -> Value {
    let mut r = json!({"type": ty});
    r.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    json!({"group": "fs", "request": r})
}

pub(super) fn group(group: &str, ty: &str, fields: Value) -> Value {
    let mut r = json!({"type": ty});
    r.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    json!({"group": group, "request": r})
}

/// Every path-carrying request, aimed at `out` (outside) or at `ws` (under
/// the root) as the table says.
fn table(out: &str, ws: &str) -> Vec<(&'static str, Value)> {
    let o = out;
    vec![
        ("fs.listDir", fs_req("listDir", json!({"path": o}))),
        (
            "fs.readFileText",
            fs_req("readFileText", json!({"path": o})),
        ),
        (
            "fs.readImageBytes",
            fs_req("readImageBytes", json!({"path": o})),
        ),
        (
            "fs.writeFileText",
            fs_req(
                "writeFileText",
                json!({"path": format!("{o}/new.txt"), "content": "x", "expectedMtimeMs": 0}),
            ),
        ),
        (
            "fs.resolvePaths",
            fs_req("resolvePaths", json!({"cwd": o, "candidates": ["a"]})),
        ),
        (
            "fs.pathInRoom (root)",
            fs_req("pathInRoom", json!({"root": o, "path": ws})),
        ),
        (
            "fs.pathInRoom (path)",
            fs_req("pathInRoom", json!({"root": ws, "path": o})),
        ),
        (
            "review.pending",
            group("review", "pending", json!({"roomId": "x", "cwd": o})),
        ),
        (
            "review.accept",
            group(
                "review",
                "accept",
                json!({"roomId": "x", "cwd": o, "path": null, "hunks": [], "contentHash": null}),
            ),
        ),
        (
            "review.accept (path escapes an in-scope cwd)",
            group(
                "review",
                "accept",
                json!({"roomId": "x", "cwd": ws, "path": "../x", "hunks": [], "contentHash": null}),
            ),
        ),
        (
            "review.reject",
            group(
                "review",
                "reject",
                json!({"roomId": "x", "cwd": o, "path": "a.txt", "hunks": [], "contentHash": null}),
            ),
        ),
        (
            "review.discoveryStart",
            group("review", "discoveryStart", json!({"roomId": "x", "cwd": o})),
        ),
        (
            "reviewSurface.scope",
            group(
                "reviewSurface",
                "scope",
                json!({"roomId": "x", "cwd": o, "scope": null, "commitSha": null}),
            ),
        ),
        (
            "reviewSurface.file (path escapes an in-scope cwd)",
            group(
                "reviewSurface",
                "file",
                json!({"roomId": "x", "cwd": ws, "path": "../x", "scope": null, "commitSha": null}),
            ),
        ),
        (
            "reviewSurface.file (cwd outside)",
            group(
                "reviewSurface",
                "file",
                json!({"roomId": "x", "cwd": o, "path": "a.txt", "scope": null, "commitSha": null}),
            ),
        ),
        (
            "reviewSurface.addThread",
            group(
                "reviewSurface",
                "addThread",
                json!({"roomId": "x", "cwd": o, "thread": {"filePath": "a.txt"}}),
            ),
        ),
        (
            "reviewSurface.addThread (absolute filePath outside)",
            group(
                "reviewSurface",
                "addThread",
                json!({"roomId": "x", "cwd": ws, "thread": {"filePath": format!("{o}/a.txt")}}),
            ),
        ),
        ("git.isRepo", group("git", "isRepo", json!({"path": o}))),
        (
            "git.inspectFolder",
            group("git", "inspectFolder", json!({"path": o})),
        ),
        (
            "git.repoIdentity",
            group("git", "repoIdentity", json!({"path": o})),
        ),
        (
            "git.headBranch",
            group("git", "headBranch", json!({"path": o})),
        ),
        ("git.status", group("git", "status", json!({"path": o}))),
        ("git.diff", group("git", "diff", json!({"path": o}))),
        (
            "git.watchStart",
            group("git", "watchStart", json!({"path": o, "skipIgnored": null})),
        ),
        (
            "git.headWatchStart",
            group("git", "headWatchStart", json!({"path": o})),
        ),
        (
            "git.proposeWorktreePath",
            group(
                "git",
                "proposeWorktreePath",
                json!({"repoPath": o, "taskSlug": "t"}),
            ),
        ),
        (
            "git.restoreWorktree",
            group(
                "git",
                "restoreWorktree",
                json!({"repoPath": o, "branch": "b", "worktreePath": format!("{o}/wt")}),
            ),
        ),
        (
            "resume.opencodeListSessions",
            group("resume", "opencodeListSessions", json!({"cwd": o})),
        ),
        (
            "resume.hermesClaimSession",
            group(
                "resume",
                "hermesClaimSession",
                json!({"cwd": o, "harnessId": "h", "pending": [], "claimed": [],
                       "localMinusUtcMinutes": 0, "profile": null}),
            ),
        ),
        (
            "resume.claudeTranscriptStat",
            group(
                "resume",
                "claudeTranscriptStat",
                json!({"sessionId": "s", "cwd": o}),
            ),
        ),
        (
            "spawnEnv.listHarnessAgents",
            group(
                "spawnEnv",
                "listHarnessAgents",
                json!({"kind": "claude", "cwd": o, "check": null}),
            ),
        ),
        (
            "harnessEvents.claudeAttach",
            group(
                "harnessEvents",
                "claudeAttach",
                json!({"harnessId": "h", "roomId": "x", "sessionId": "s", "cwd": o, "freshProcess": true}),
            ),
        ),
        (
            "harnessEvents.opencodeAttach",
            group(
                "harnessEvents",
                "opencodeAttach",
                json!({"harnessId": "h", "roomId": "x", "cwd": o, "port": 1,
                       "sessionId": null, "sidecarGeneration": null}),
            ),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn every_path_family_refuses_a_path_outside_the_scope() {
    let e = env();
    let (o, ws) = (s(&e.outside), s(&e.root));
    for (name, req) in table(&o, &ws) {
        let r = remote(&e.d, req).await;
        // A review path that is not under the room folder has no key.
        let want = if name.contains("escapes") || name.contains("absolute filePath") {
            "not_relative"
        } else {
            "outside_remote_scope"
        };
        assert_eq!(r.unwrap_err(), want, "{name}");
    }
    // Nothing the writes or watches would have made exists.
    assert!(!e.outside.join("new.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_requests_are_not_refused_by_the_gate_under_the_root() {
    let e = env();
    let ws = s(&e.root);
    // The gate lets these through; whatever the handler then says is its own.
    for (name, req) in table(&ws, &ws) {
        if name.contains("escapes") {
            continue;
        }
        if let Err(code) = remote(&e.d, req).await {
            assert!(
                !matches!(
                    code.as_str(),
                    "outside_remote_scope"
                        | "outside_workspace_root"
                        | "no_workspace_root"
                        | "not_relative"
                ),
                "{name}: {code}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn resolve_paths_answers_null_for_an_out_of_scope_candidate_instead_of_refusing() {
    let e = env();
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": s(&e.root)
    }))
    .unwrap();
    e.d.db.save_all(&[room]).unwrap();
    std::fs::write(e.root.join("in.txt"), "x").unwrap();
    std::fs::write(e.outside.join("out.txt"), "x").unwrap();
    let r = remote(
        &e.d,
        fs_req(
            "resolvePaths",
            json!({"cwd": s(&e.root), "candidates": [s(&e.outside.join("out.txt")), "in.txt"]}),
        ),
    )
    .await;
    let Ok(skein_proto::Reply::Json(v)) = r else {
        panic!("not answered: {r:?}");
    };
    assert_eq!(v, json!([null, s(&e.root.join("in.txt"))]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_path_that_is_absolute_is_not_relative() {
    let e = env();
    let ws = s(&e.root);
    for p in [s(&e.outside.join("a.txt"))] {
        let r = remote(
            &e.d,
            group(
                "reviewSurface",
                "file",
                json!({"roomId": "x", "cwd": ws, "path": p, "scope": null, "commitSha": null}),
            ),
        )
        .await;
        assert_eq!(r.unwrap_err(), "not_relative", "{p}");
    }
}

fn fetch_req(room: &str) -> Value {
    group(
        "design",
        "fetch",
        json!({"roomId": room, "path": "in.txt", "query": null, "offset": 0}),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn design_fetch_needs_the_room_folder_in_the_remote_scope() {
    let e = env();
    let fs_root = if cfg!(windows) { "C:\\" } else { "/" };
    let rooms: Vec<skein_proto::rooms::Room> = [
        ("ok", s(&e.root)),
        ("fsroot", fs_root.to_owned()),
        ("rel", "relative/dir".to_owned()),
    ]
    .iter()
    .map(|(id, cwd)| {
        serde_json::from_value(json!({
            "id": id, "name": id, "task": "", "status": "idle", "badge": 0,
            "harnesses": [], "activeHarnessId": "", "cwd": cwd
        }))
        .unwrap()
    })
    .collect();
    e.d.db.save_all(&rooms).unwrap();
    std::fs::write(e.root.join("in.txt"), "x").unwrap();
    for id in ["fsroot", "rel"] {
        let r = remote(&e.d, fetch_req(id)).await;
        assert!(
            matches!(
                r.as_ref().err().map(String::as_str),
                Some("outside_remote_scope" | "not_absolute")
            ),
            "{id}: {r:?}"
        );
    }
    assert!(remote(&e.d, fetch_req("ok")).await.is_ok());
    assert!(local(&e.d, fetch_req("ok")).await.is_ok());
    // An unknown room stays the handler's own error.
    let r = remote(&e.d, fetch_req("nope")).await;
    assert_eq!(r.unwrap_err(), "unknown room nope");
}

struct UnitSink;

impl crate::stream_sink::StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn design_list_entries_and_watch_start_need_the_room_folder_in_the_remote_scope() {
    use crate::dispatch::ClientStream;

    let e = env();
    let fs_root = if cfg!(windows) { "C:\\" } else { "/" };
    let rooms: Vec<skein_proto::rooms::Room> = [
        ("ok", s(&e.root)),
        ("fsroot", fs_root.to_owned()),
        ("rel", "relative/dir".to_owned()),
    ]
    .iter()
    .map(|(id, cwd)| {
        serde_json::from_value(json!({
            "id": id, "name": id, "task": "", "status": "idle", "badge": 0,
            "harnesses": [], "activeHarnessId": "", "cwd": cwd
        }))
        .unwrap()
    })
    .collect();
    e.d.db.save_all(&rooms).unwrap();
    let list = |room: &str| group("design", "listEntries", json!({"roomId": room}));
    let watch = |room: &str| group("design", "watchStart", json!({"roomId": room}));
    let remote_watch = |room: &str| {
        let d = e.d.clone();
        let req = request(watch(room));
        async move {
            d.dispatch_with(
                RequestContext::remote(Some(1), "dev".into()),
                req,
                Some(ClientStream::Unit(Box::new(UnitSink))),
            )
            .await
        }
    };
    for id in ["fsroot", "rel"] {
        for r in [remote(&e.d, list(id)).await, remote_watch(id).await] {
            assert!(
                matches!(
                    r.as_ref().err().map(String::as_str),
                    Some("outside_remote_scope" | "not_absolute")
                ),
                "{id}: {r:?}"
            );
        }
    }
    assert!(remote(&e.d, list("ok")).await.is_ok());
    assert!(remote_watch("ok").await.is_ok());
    assert!(local(&e.d, list("fsroot")).await.is_ok());
    // An unknown room stays the handler's own error.
    assert_eq!(
        remote(&e.d, list("nope")).await.unwrap_err(),
        "unknown room nope"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn design_fetch_claims_no_path_and_the_handler_refuses_traversal() {
    let e = env();
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": s(&e.root)
    }))
    .unwrap();
    e.d.db.save_all(&[room]).unwrap();
    std::fs::write(e.root.join("in.txt"), "x").unwrap();
    std::fs::write(e.outside.join("out.txt"), "secret").unwrap();
    for p in [
        "in.txt",
        "../outside/out.txt",
        &s(&e.outside.join("out.txt")),
    ] {
        let r = remote(
            &e.d,
            group(
                "design",
                "fetch",
                json!({"roomId": "r1", "path": p, "query": null, "offset": 0}),
            ),
        )
        .await;
        // Never refused by the gate; the handler answers 404 for what it refuses.
        let Ok(skein_proto::Reply::Bytes(b)) = r else {
            panic!("{p}: {r:?}");
        };
        let (meta, body) = skein_proto::design_fetch::decode_design_fetch(&b).unwrap();
        assert_eq!(meta.status, if p == "in.txt" { 200 } else { 404 }, "{p}");
        assert_eq!(
            body,
            if p == "in.txt" { &b"x"[..] } else { &b""[..] },
            "{p}"
        );
    }
}

#[test]
fn browse_claims_its_path_under_the_workspace_root_rule() {
    use super::claims::{Claim, claims};

    let browse = request(group("workspaces", "browse", json!({"path": "/p"})));
    assert_eq!(claims(&browse), Ok(vec![Claim::Root("/p".into())]));
    let list = request(group("workspaces", "list", json!({})));
    assert_eq!(claims(&list), Ok(vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_browse_is_held_to_the_workspace_root() {
    let e = env();
    let browse = |path: &Path| group("workspaces", "browse", json!({"path": s(path)}));
    assert!(remote(&e.d, browse(&e.root)).await.is_ok());
    for (path, want) in [
        (e.outside.clone(), "outside_workspace_root"),
        // The gate answers before the handler: no existence oracle.
        (e.outside.join("missing"), "outside_workspace_root"),
        (e.root.join("missing"), "not_found"),
    ] {
        let r = remote(&e.d, browse(&path)).await;
        assert_eq!(r.unwrap_err(), want, "{}", path.display());
    }
}
