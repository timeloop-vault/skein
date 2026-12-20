//! Dispatcher tests for the git and fs groups (#794).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use skein_proto::request::{FsRequest, GitRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{ClientStream, Dispatcher};
use crate::stream_sink::StreamSink;
use crate::transport::{DaemonLink, InProcessLink};

struct UnitSink(Arc<Mutex<u32>>);

impl StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        *self.0.lock().unwrap() += 1;
        Ok(())
    }
}

/// A dispatcher over a db that has one room whose folder is `room_dir`.
fn dispatcher_with_room(room_dir: &std::path::Path) -> (TempDir, Arc<Dispatcher>) {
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

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn git(r: GitRequest) -> Request {
    Request::Git(r)
}

fn fs(r: FsRequest) -> Request {
    Request::Fs(r)
}

fn path_of(dir: &TempDir) -> String {
    dir.path().to_string_lossy().into_owned()
}

fn image_path(dir: &TempDir) -> String {
    dir.path().join("p.png").to_string_lossy().into_owned()
}

fn unit_stream() -> ClientStream {
    ClientStream::Unit(Box::new(UnitSink(Arc::default())))
}

#[tokio::test(flavor = "multi_thread")]
async fn workspaces_requests_answer_through_the_dispatcher() {
    use skein_proto::request::WorkspacesRequest;

    let data = TempDir::new().unwrap();
    let mut d = test_dispatcher(data.path());
    let none = d
        .dispatch(Request::Workspaces(WorkspacesRequest::List), None)
        .await;
    assert_eq!(
        json_of(none),
        json!({"root": null, "entries": [], "truncated": false})
    );
    let refused = d
        .dispatch(
            Request::Workspaces(WorkspacesRequest::Browse { path: "/".into() }),
            None,
        )
        .await;
    assert_eq!(refused.unwrap_err(), "no_workspace_root");

    let root = TempDir::new().unwrap();
    git2::Repository::init(root.path().join("repo")).unwrap();
    std::fs::create_dir_all(root.path().join("plain")).unwrap();
    Arc::get_mut(&mut d).unwrap().workspaces =
        crate::workspaces::Workspaces::configure(root.path()).unwrap();
    let listed = json_of(
        d.dispatch(Request::Workspaces(WorkspacesRequest::List), None)
            .await,
    );
    assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
    assert_eq!(listed["entries"][0]["name"], "repo");
    let browsed = json_of(
        d.dispatch(
            Request::Workspaces(WorkspacesRequest::Browse {
                path: listed["root"].as_str().unwrap().to_owned(),
            }),
            None,
        )
        .await,
    );
    assert_eq!(browsed["entries"].as_array().unwrap().len(), 2);
    assert!(Dispatcher::yields(&Request::Workspaces(
        WorkspacesRequest::List
    )));
}

#[tokio::test(flavor = "multi_thread")]
async fn git_requests_answer_through_the_dispatcher() {
    let repo_dir = TempDir::new().unwrap();
    git2::Repository::init(repo_dir.path()).unwrap();
    let (_db, d) = dispatcher_with_room(repo_dir.path());
    let path = path_of(&repo_dir);

    let is_repo = d
        .dispatch(git(GitRequest::IsRepo { path: path.clone() }), None)
        .await;
    assert_eq!(json_of(is_repo), json!(true));

    let status = d
        .dispatch(git(GitRequest::Status { path: path.clone() }), None)
        .await;
    assert_eq!(json_of(status), json!([]));

    let branch = d
        .dispatch(git(GitRequest::HeadBranch { path: path.clone() }), None)
        .await;
    assert!(branch.is_ok());

    let identity = d
        .dispatch(git(GitRequest::RepoIdentity { path }), None)
        .await;
    assert!(identity.is_ok());

    let missing = TempDir::new().unwrap().path().join("gone");
    let err = d
        .dispatch(
            git(GitRequest::Diff {
                path: missing.to_string_lossy().into_owned(),
            }),
            None,
        )
        .await;
    assert!(err.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn fs_requests_answer_through_the_dispatcher() {
    let room_dir = TempDir::new().unwrap();
    std::fs::write(room_dir.path().join("a.txt"), "hello").unwrap();
    std::fs::write(room_dir.path().join("p.png"), [1u8, 2, 3]).unwrap();
    let (_db, d) = dispatcher_with_room(room_dir.path());
    let file = room_dir.path().join("a.txt").to_string_lossy().into_owned();

    let listing = json_of(
        d.dispatch(
            fs(FsRequest::ListDir {
                path: path_of(&room_dir),
            }),
            None,
        )
        .await,
    );
    assert_eq!(listing.as_array().unwrap().len(), 2);

    let read = json_of(
        d.dispatch(fs(FsRequest::ReadFileText { path: file.clone() }), None)
            .await,
    );
    assert_eq!(read["content"], "hello");
    let mtime = read["mtime_ms"].as_i64().unwrap();

    let new_mtime = json_of(
        d.dispatch(
            fs(FsRequest::WriteFileText {
                path: file,
                content: "bye".into(),
                expected_mtime_ms: mtime,
            }),
            None,
        )
        .await,
    );
    assert!(new_mtime.is_i64());

    let image = room_dir.path().join("p.png").to_string_lossy().into_owned();
    let bytes = d
        .dispatch(fs(FsRequest::ReadImageBytes { path: image }), None)
        .await
        .unwrap();
    assert_eq!(bytes, Reply::Bytes(vec![1, 2, 3]));

    let resolved = json_of(
        d.dispatch(
            fs(FsRequest::ResolvePaths {
                cwd: path_of(&room_dir),
                candidates: vec!["a.txt".into(), "nope.txt".into()],
            }),
            None,
        )
        .await,
    );
    assert_eq!(
        resolved,
        json!([room_dir.path().join("a.txt").to_string_lossy(), null])
    );
    let rel = json_of(
        d.dispatch(
            fs(FsRequest::PathInRoom {
                root: path_of(&room_dir),
                path: image_path(&room_dir),
            }),
            None,
        )
        .await,
    );
    assert_eq!(rel, json!("p.png"));

    let outside = TempDir::new().unwrap();
    let denied = d
        .dispatch(
            fs(FsRequest::ListDir {
                path: path_of(&outside),
            }),
            None,
        )
        .await;
    assert_eq!(denied.unwrap_err(), "path is outside every room's folder");
}

#[tokio::test]
async fn a_stream_for_a_non_streaming_request_is_refused() {
    let room_dir = TempDir::new().unwrap();
    let (_db, d) = dispatcher_with_room(room_dir.path());
    let err = d
        .dispatch(
            git(GitRequest::IsRepo { path: "x".into() }),
            Some(unit_stream()),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "git.isRepo does not take a stream");
    let err = d
        .dispatch(
            fs(FsRequest::ListDir { path: "x".into() }),
            Some(unit_stream()),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "fs.listDir does not take a stream");
}

#[tokio::test]
async fn a_watch_request_needs_a_unit_stream() {
    struct PtyOut;
    impl StreamSink<crate::pty::PtyEvent> for PtyOut {
        fn send(&self, _: crate::pty::PtyEvent) -> Result<(), String> {
            Ok(())
        }
    }
    let room_dir = TempDir::new().unwrap();
    let (_db, d) = dispatcher_with_room(room_dir.path());
    let watch = || {
        git(GitRequest::WatchStart {
            path: path_of(&room_dir),
            skip_ignored: None,
        })
    };
    let err = d.dispatch(watch(), None).await.unwrap_err();
    assert_eq!(err, "git.watchStart needs a stream");

    let err = d
        .dispatch(watch(), Some(ClientStream::Pty(Box::new(PtyOut))))
        .await
        .unwrap_err();
    assert_eq!(err, "git.watchStart needs a unit stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_requests_complete_under_request_now() {
    let repo_dir = TempDir::new().unwrap();
    git2::Repository::init(repo_dir.path()).unwrap();
    let (_db, d) = dispatcher_with_room(repo_dir.path());
    let link = InProcessLink::new(d);
    let path = path_of(&repo_dir);

    let proposed = link
        .request_now(
            git(GitRequest::ProposeWorktreePath {
                repo_path: path.clone(),
                task_slug: "t".into(),
            }),
            None,
        )
        .unwrap();
    assert!(matches!(proposed, Reply::Json(Value::String(_))));

    let id = json_of(link.request_now(
        git(GitRequest::WatchStart {
            path: path.clone(),
            skip_ignored: Some(true),
        }),
        Some(unit_stream()),
    ));
    let id = id.as_str().unwrap().to_owned();

    let head = json_of(link.request_now(
        git(GitRequest::HeadWatchStart { path }),
        Some(unit_stream()),
    ));
    assert!(head.is_string());

    let stopped = json_of(link.request_now(git(GitRequest::WatchStop { id }), None));
    assert_eq!(stopped, Value::Null);
}
