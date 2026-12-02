//! The review-baseline group through `Dispatcher::dispatch` (#794).

use std::fs;
use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::ReviewRequest as R;
use skein_proto::{Reply, Request, Response};
use skein_review::FileState;
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::db::Database;
use crate::transport::{DaemonLink, InProcessLink};

/// A worktree with `a.txt` on disk and a baseline row holding `base`.
fn fixture(base: &str, disk: &str) -> (TempDir, Dispatcher, String) {
    let tmp = TempDir::new().unwrap();
    let work = tmp.path().join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("a.txt"), disk).unwrap();
    let db = Database::open(&tmp.path().join("skein.db")).unwrap();
    set_baseline(&db, base);
    let cwd = work.to_string_lossy().into_owned();
    let d = test_dispatcher(db, tmp.path());
    (tmp, d, cwd)
}

fn set_baseline(db: &Database, base: &str) {
    let (kind, content) = skein_review::encode(&FileState::Text(base.to_owned()));
    db.advance_review_baseline("r1", "a.txt", kind, content.as_deref(), 1)
        .unwrap();
}

async fn call(d: &Dispatcher, r: R) -> Response {
    d.dispatch(Request::Review(r), None).await
}

async fn ok(d: &Dispatcher, r: R) -> Value {
    match call(d, r).await.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn pending(cwd: &str) -> R {
    R::Pending {
        room_id: "r1".into(),
        cwd: cwd.into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pending_lists_a_changed_file_and_accept_clears_it() {
    let (tmp, d, cwd) = fixture("one\n", "one\ntwo\n");
    let list = ok(&d, pending(&cwd)).await;
    let file = &list[0];
    assert_eq!(file["path"], "a.txt");
    assert_eq!(file["change"], "modified");
    assert_eq!(file["additions"], 1);
    let hash = file["contentHash"].as_str().unwrap().to_owned();

    let stale = call(
        &d,
        R::Accept {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            path: Some("a.txt".into()),
            hunks: json!([]),
            content_hash: Some("0".into()),
        },
    )
    .await;
    assert!(stale.unwrap_err().starts_with("the file changed"));

    let moved = ok(
        &d,
        R::Accept {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            path: Some("a.txt".into()),
            hunks: json!([]),
            content_hash: Some(hash),
        },
    )
    .await;
    assert_eq!(moved, json!(1));
    assert_eq!(ok(&d, pending(&cwd)).await, json!([]));
    // Accept never writes the working tree.
    let disk = fs::read_to_string(tmp.path().join("work/a.txt")).unwrap();
    assert_eq!(disk, "one\ntwo\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_all_moves_every_pending_file() {
    let (_tmp, d, cwd) = fixture("one\n", "one\ntwo\n");
    let moved = ok(
        &d,
        R::Accept {
            room_id: "r1".into(),
            cwd: cwd.clone(),
            path: None,
            hunks: json!([]),
            content_hash: None,
        },
    )
    .await;
    assert_eq!(moved, json!(1));
    assert_eq!(ok(&d, pending(&cwd)).await, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn reject_restores_the_file_and_leaves_the_baseline() {
    let (tmp, d, cwd) = fixture("one\n", "one\ntwo\n");
    let reject = |path: &str| R::Reject {
        room_id: "r1".into(),
        cwd: cwd.clone(),
        path: path.into(),
        hunks: json!([]),
        content_hash: None,
    };
    assert_eq!(ok(&d, reject("a.txt")).await, Value::Null);
    let disk = fs::read_to_string(tmp.path().join("work/a.txt")).unwrap();
    assert_eq!(disk, "one\n");
    let row = d.db.review_baseline("r1", "a.txt").unwrap().unwrap();
    assert_eq!(row.content.as_deref(), Some("one\n"));

    let missing = call(&d, reject("nope.txt")).await;
    assert_eq!(missing.unwrap_err(), "no review baseline for nope.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_hunks_argument_names_itself() {
    let (_tmp, d, cwd) = fixture("one\n", "one\ntwo\n");
    let bad = call(
        &d,
        R::Accept {
            room_id: "r1".into(),
            cwd,
            path: Some("a.txt".into()),
            hunks: json!("nope"),
            content_hash: None,
        },
    )
    .await;
    assert!(
        bad.unwrap_err()
            .starts_with("invalid args `hunks` for command `review_accept`:")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn discovery_start_completes_under_request_now_and_is_stopped_by_id() {
    let (tmp, d, cwd) = fixture("one\n", "one\n");
    let watcher = d.watcher.clone();
    let link = InProcessLink::new(Arc::new(d));
    let id = match link
        .request_now(
            Request::Review(R::DiscoveryStart {
                room_id: "r1".into(),
                cwd,
            }),
            None,
        )
        .unwrap()
    {
        Reply::Json(Value::String(id)) => id,
        other => panic!("not an id: {other:?}"),
    };
    // The same stop `git_watch_stop` runs: the watch table is shared.
    watcher.stop(&id);

    let empty = link.request_now(
        Request::Review(R::DiscoveryStart {
            room_id: "r1".into(),
            cwd: String::new(),
        }),
        None,
    );
    assert_eq!(empty.unwrap_err(), "cwd must not be empty");
    drop(tmp);
}
