//! The review-surface group through `Dispatcher::dispatch` (#794).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::ReviewSurfaceRequest as R;
use skein_proto::rooms::Room;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::spawn_settings::ProjectSettings;

/// A repository with one commit and a database beside it. git2, never a
/// spawned `git` (a hook's `GIT_DIR` would redirect it).
fn fixture() -> (TempDir, Arc<Dispatcher>, String) {
    let tmp = TempDir::new().unwrap();
    let repo = git2::Repository::init(tmp.path()).unwrap();
    fs::write(tmp.path().join("a.txt"), "one\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("t", "t@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    // The db's WAL sidecars would otherwise show up as untracked files.
    fs::write(tmp.path().join(".git/info/exclude"), "skein.db*\n").unwrap();
    let cwd = tmp.path().to_string_lossy().into_owned();
    let d = test_dispatcher(tmp.path());
    (tmp, d, cwd)
}

async fn call(d: &Arc<Dispatcher>, r: R) -> Response {
    d.dispatch(Request::ReviewSurface(r), None).await
}

async fn ok(d: &Arc<Dispatcher>, r: R) -> Value {
    match call(d, r).await.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_added_replied_to_and_resolved() {
    let (_tmp, d, cwd) = fixture();
    let thread = ok(
        &d,
        R::AddThread {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            thread: json!({"scope": "file", "filePath": "a.txt", "body": "why?"}),
        },
    )
    .await;
    let tid = thread["id"].as_str().unwrap().to_owned();
    assert_eq!(thread["comments"][0]["body"], "why?");

    let reply = ok(
        &d,
        R::Reply {
            room_id: "r1".into(),
            thread_id: tid.clone(),
            body: "because".into(),
        },
    )
    .await;
    assert_eq!(reply["body"], "because");
    assert_eq!(reply["authorKind"], "user");

    let resolved = ok(
        &d,
        R::ResolveThread {
            thread_id: tid.clone(),
            resolved: true,
        },
    )
    .await;
    assert_eq!(resolved, Value::Null);
    assert!(
        d.db.review_thread(&tid)
            .unwrap()
            .unwrap()
            .resolved_ms
            .is_some()
    );

    let gone = call(
        &d,
        R::ResolveThread {
            thread_id: "nope".into(),
            resolved: true,
        },
    )
    .await;
    assert_eq!(gone.unwrap_err(), "that thread no longer exists");
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_and_edits_refuse_an_empty_body_and_a_missing_target() {
    let (_tmp, d, _cwd) = fixture();
    let empty = call(
        &d,
        R::Reply {
            room_id: "r1".into(),
            thread_id: "t".into(),
            body: "  ".into(),
        },
    )
    .await;
    assert_eq!(empty.unwrap_err(), "a comment needs a body");
    let missing = call(
        &d,
        R::Reply {
            room_id: "r1".into(),
            thread_id: "t".into(),
            body: "x".into(),
        },
    )
    .await;
    assert_eq!(missing.unwrap_err(), "that thread no longer exists");
    let edit = call(
        &d,
        R::EditComment {
            comment_id: "c".into(),
            body: String::new(),
        },
    )
    .await;
    assert_eq!(edit.unwrap_err(), "a comment needs a body");
    let edit = call(
        &d,
        R::EditComment {
            comment_id: "c".into(),
            body: "x".into(),
        },
    )
    .await;
    assert_eq!(edit.unwrap_err(), "that comment no longer exists");
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_viewed_sets_and_clears() {
    let (_tmp, d, _cwd) = fixture();
    let mark = |viewed| R::MarkViewed {
        room_id: "r1".into(),
        path: "a.txt".into(),
        content_hash: "h1".into(),
        viewed,
    };
    assert_eq!(ok(&d, mark(true)).await, Value::Null);
    assert_eq!(
        d.db.review_viewed_for_room("r1").unwrap(),
        vec![("a.txt".to_owned(), "h1".to_owned())]
    );
    assert_eq!(ok(&d, mark(false)).await, Value::Null);
    assert_eq!(d.db.review_viewed_for_room("r1").unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn signoff_status_and_set_round_trip() {
    let (_tmp, d, cwd) = fixture();
    let status = ok(
        &d,
        R::SignoffStatus {
            room_id: "r1".into(),
            cwd: cwd.clone(),
        },
    )
    .await;
    assert_eq!(status["approved"], false);
    assert_eq!(status["stale"], false);
    let set = ok(
        &d,
        R::SetSignoff {
            room_id: "r1".into(),
            cwd,
            approved: true,
            note: Some("ok".into()),
        },
    )
    .await;
    assert_eq!(set["approved"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn signoff_status_reports_whether_the_project_requires_one() {
    let (_tmp, d, cwd) = fixture();
    let required = |room_id: &str| {
        let r = R::SignoffStatus {
            room_id: room_id.into(),
            cwd: cwd.clone(),
        };
        let d = Arc::clone(&d);
        async move { ok(&d, r).await["required"].clone() }
    };
    d.db.save_all(&[room("r1", &cwd)]).unwrap();
    assert_eq!(required("r1").await, true);

    d.spawn_env.settings.write().projects.insert(
        format!("path:{cwd}"),
        ProjectSettings {
            signoff_required: Some(false),
            name: None,
        },
    );
    assert_eq!(required("r1").await, false);
    assert_eq!(required("unknown").await, true);
    let set = ok(
        &d,
        R::SetSignoff {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            approved: true,
            note: None,
        },
    )
    .await;
    assert_eq!(set["required"], false);
}

fn room(id: &str, cwd: &str) -> Room {
    serde_json::from_value(json!({
        "id": id, "name": id, "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": cwd,
    }))
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn scope_defaults_to_branch_and_a_bad_scope_names_its_argument() {
    let (_tmp, d, cwd) = fixture();
    let dto = ok(
        &d,
        R::Scope {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            scope: None,
            commit_sha: None,
        },
    )
    .await;
    assert!(dto["files"].is_array());
    let bad = call(
        &d,
        R::Scope {
            room_id: "r1".into(),
            cwd,
            scope: Some(json!("sideways")),
            commit_sha: None,
        },
    )
    .await;
    assert!(
        bad.unwrap_err()
            .starts_with("invalid args `scope` for command `review_scope`:")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn image_bytes_answer_with_a_bytes_reply() {
    let (tmp, d, cwd) = fixture();
    let png = [0x89, b'P', b'N', b'G', 1, 2, 3, 4];
    fs::write(tmp.path().join("i.png"), png).unwrap();
    let image = |path: &str| R::ImageBytes {
        room_id: "r1".into(),
        cwd: cwd.clone(),
        path: path.into(),
        scope: json!("branch"),
        commit_sha: None,
        side: "new".into(),
    };
    assert_eq!(
        call(&d, image("i.png")).await.unwrap(),
        Reply::Bytes(png.to_vec())
    );
    assert_eq!(call(&d, image("a.txt")).await.unwrap_err(), "notimage");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_is_refused() {
    let (_tmp, d, _cwd) = fixture();
    let r = d
        .dispatch(
            Request::ReviewSurface(R::DeleteThread {
                thread_id: "t".into(),
            }),
            Some(super::ClientStream::Unit(Box::new(NoStream))),
        )
        .await;
    assert_eq!(
        r.unwrap_err(),
        "reviewSurface.deleteThread does not take a stream"
    );
}

struct NoStream;

impl crate::stream_sink::StreamSink<()> for NoStream {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}
