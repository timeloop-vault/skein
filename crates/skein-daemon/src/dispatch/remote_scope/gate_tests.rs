//! The gate in `dispatch_with` (#982): the few cases that prove the wiring.
//! The per-family table of requests is a later step.

use skein_proto::request::{AcceptRequest, DaemonRequest, FsRequest};
use skein_proto::{Request, Response};
use tempfile::TempDir;

use crate::dispatch::test_support::{test_dispatcher, test_dispatcher_with_root};
use crate::dispatch::{Dispatcher, RequestContext};

use super::GATE_CODES;

async fn as_remote(d: &std::sync::Arc<Dispatcher>, request: Request) -> Response {
    d.dispatch_with(
        RequestContext::remote(None, "dev1".to_owned()),
        request,
        None,
    )
    .await
}

fn list_dir(path: &std::path::Path) -> Request {
    Request::Fs(FsRequest::ListDir {
        path: path.to_string_lossy().into_owned(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_daemon_stop_is_local_only_and_nothing_stops() {
    let tmp = TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let r = as_remote(&d, Request::Daemon(DaemonRequest::Stop)).await;
    assert_eq!(r.unwrap_err(), "local_only");
    assert!(!d.lifecycle.is_stopping());
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_accept_is_local_only() {
    let tmp = TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let set = AcceptRequest::Set {
        enabled: Some(false),
        address: None,
        port: None,
        workspace_root: None,
    };
    for request in [AcceptRequest::Status, set, AcceptRequest::LocalInfo] {
        let r = as_remote(&d, Request::Accept(request)).await;
        assert_eq!(r.unwrap_err(), "local_only");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_daemon_status_works() {
    let tmp = TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let r = as_remote(&d, Request::Daemon(DaemonRequest::Status)).await;
    assert!(r.is_ok(), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_path_is_refused_without_a_workspace_root() {
    let tmp = TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let dir = tmp.path().join("elsewhere");
    std::fs::create_dir_all(&dir).unwrap();
    let r = as_remote(&d, list_dir(&dir)).await;
    assert_eq!(r.unwrap_err(), "no_workspace_root");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_path_is_not_gated() {
    let tmp = TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let dir = tmp.path().join("elsewhere");
    std::fs::create_dir_all(&dir).unwrap();
    // It still fails: no room owns the folder. But not with a gate code.
    let err = d.dispatch(list_dir(&dir), None).await.unwrap_err();
    assert!(!GATE_CODES.contains(&err.as_str()), "{err}");
    // And a local stop is not refused by the gate either.
    let stop = d.dispatch(Request::Daemon(DaemonRequest::Stop), None).await;
    if let Err(e) = stop {
        assert!(!GATE_CODES.contains(&e.as_str()), "{e}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn with_a_root_a_path_under_it_passes_and_one_outside_does_not() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("work");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let d = test_dispatcher_with_root(&tmp.path().join("data"), &root);
    let r = as_remote(&d, list_dir(&root)).await;
    // Past the gate; the fs handler has its own room rule and may refuse.
    if let Err(e) = r {
        assert!(!GATE_CODES.contains(&e.as_str()), "{e}");
    }
    let r = as_remote(&d, list_dir(&outside)).await;
    assert_eq!(r.unwrap_err(), "outside_remote_scope");
}
