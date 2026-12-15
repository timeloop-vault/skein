//! `request_now` refuses a yielding request before it runs, and the
//! blocking-pool backstop (#920).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;
use skein_proto::request::{
    FsRequest, HarnessEventsRequest, PtyRequest, RoomsRequest, RunnerRequest,
};
use skein_proto::{Reply, Request, RequestName};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{Dispatcher, blocking, poll_once_now};
use crate::transport::{DaemonLink, InProcessLink};

const NAME: RequestName = RequestName::new("fs", "writeFileText");

fn write_request(path: &str, content: &str, mtime: i64) -> Request {
    Request::Fs(FsRequest::WriteFileText {
        path: path.to_owned(),
        content: content.to_owned(),
        expected_mtime_ms: mtime,
    })
}

/// Lets the blocking pool run anything that was queued.
async fn drain_pool() {
    for _ in 0..3 {
        tokio::task::spawn_blocking(|| ()).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(5)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_request_now_runs_no_blocking_work() {
    let room_dir = TempDir::new().unwrap();
    let file = room_dir.path().join("a.txt");
    std::fs::write(&file, "old").unwrap();
    let path = file.to_string_lossy().into_owned();
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": room_dir.path().to_string_lossy()
    }))
    .unwrap();
    d.db.save_all(&[room]).unwrap();
    let link = InProcessLink::new(d);

    let mtime = match link
        .request(
            Request::Fs(FsRequest::ReadFileText { path: path.clone() }),
            None,
        )
        .await
        .unwrap()
    {
        Reply::Json(v) => v["mtime_ms"].as_i64().unwrap(),
        Reply::Bytes(_) => panic!("bytes reply"),
    };

    for _ in 0..50 {
        let err = link
            .request_now(write_request(&path, "new", mtime), None)
            .unwrap_err();
        assert_eq!(err, "fs.writeFileText would yield; use request");
        drain_pool().await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
    }

    link.request(write_request(&path, "new", mtime), None)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_request_now_still_runs() {
    let data = TempDir::new().unwrap();
    let link = InProcessLink::new(test_dispatcher(data.path()));
    // `pty.requestRedraw` is one of the three the app sends as RequestNow.
    let reply = link
        .request_now(
            Request::Pty(PtyRequest::RequestRedraw {
                id: "nope".into(),
                attach_id: 1,
            }),
            None,
        )
        .unwrap();
    assert!(matches!(reply, Reply::Json(_)));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocking_is_refused_inside_a_now_poll_and_queues_nothing() {
    let ran = Arc::new(AtomicBool::new(false));
    for _ in 0..50 {
        let flag = ran.clone();
        let out = poll_once_now(
            NAME,
            Box::pin(async move {
                blocking(move || {
                    flag.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .await
            }),
        );
        assert_eq!(
            out,
            Some(Err("fs.writeFileText would yield; use request".to_owned()))
        );
        drain_pool().await;
        assert!(!ran.load(Ordering::SeqCst));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blocking_runs_normally_outside_a_now_poll() {
    let n = blocking(|| Ok(7)).await.unwrap();
    assert_eq!(n, 7);
}

#[test]
fn the_yields_table_matches_what_the_app_sends_as_request_now() {
    let yields = [
        Request::Rooms(RoomsRequest::Flush),
        Request::Runner(RunnerRequest::Stop {
            harness_id: "h".into(),
        }),
        Request::HarnessEvents(HarnessEventsRequest::ClaudeDetach {
            harness_id: "h".into(),
        }),
        Request::HarnessEvents(HarnessEventsRequest::ClaudeAttach {
            harness_id: "h".into(),
            room_id: "r".into(),
            session_id: "s".into(),
            cwd: ".".into(),
            fresh_process: false,
        }),
    ];
    for r in &yields {
        assert!(Dispatcher::yields(r), "{}", r.name_parts());
    }
    let accepted = [
        Request::Pty(PtyRequest::Write {
            id: "p".into(),
            data: "x".into(),
            attach_id: None,
        }),
        Request::Pty(PtyRequest::Resize {
            id: "p".into(),
            rows: 1,
            cols: 1,
            attach_id: None,
        }),
        Request::Pty(PtyRequest::RequestRedraw {
            id: "p".into(),
            attach_id: 1,
        }),
    ];
    for r in &accepted {
        assert!(!Dispatcher::yields(r), "{}", r.name_parts());
    }
}
