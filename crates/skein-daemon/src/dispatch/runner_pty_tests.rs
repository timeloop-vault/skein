//! Dispatcher tests for the runner and PTY groups (#794). No PTY is spawned
//! (the runner's own tests cover that): these cover the stream rules, the
//! replies for an unknown harness or pty, and the sync/async split.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{PtyRequest, RunnerRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::{BlockingPoolHeld, one_blocking_slot_runtime, test_dispatcher};
use super::{ClientStream, Dispatcher};
use crate::pty::PtyEvent;
use crate::stream_sink::StreamSink;
use crate::transport::{DaemonLink, InProcessLink};

struct PtySink;

impl StreamSink<PtyEvent> for PtySink {
    fn send(&self, _event: PtyEvent) -> Result<(), String> {
        Ok(())
    }
}

struct UnitSink;

impl StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}

fn dispatcher() -> (TempDir, Arc<Dispatcher>) {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    (dir, d)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn ensure() -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".into(),
        harness_id: "h".into(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
        run_shell: None,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn ensure_running_needs_a_pty_stream() {
    let (_dir, d) = dispatcher();
    let none = d.dispatch(ensure(), None).await.unwrap_err();
    assert_eq!(none, "runner.ensureRunning needs a stream");
    let wrong = d
        .dispatch(ensure(), Some(ClientStream::Unit(Box::new(UnitSink))))
        .await
        .unwrap_err();
    assert_eq!(wrong, "runner.ensureRunning needs a pty stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn ensure_running_an_unknown_harness_is_refused_with_its_code() {
    let (_dir, d) = dispatcher();
    let err = d
        .dispatch(ensure(), Some(ClientStream::Pty(Box::new(PtySink))))
        .await
        .unwrap_err();
    assert!(err.contains(": "), "{err}");
    assert!(err.ends_with("no such harness in that room"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_other_requests_refuse_a_stream() {
    let (_dir, d) = dispatcher();
    let stop = Request::Runner(RunnerRequest::Stop {
        harness_id: "h".into(),
    });
    let err = d
        .dispatch(stop, Some(ClientStream::Pty(Box::new(PtySink))))
        .await
        .unwrap_err();
    assert_eq!(err, "runner.stop does not take a stream");
    let write = Request::Pty(PtyRequest::Write {
        id: "p".into(),
        data: "x".into(),
        attach_id: None,
    });
    let err = d
        .dispatch(write, Some(ClientStream::Pty(Box::new(PtySink))))
        .await
        .unwrap_err();
    assert_eq!(err, "pty.write does not take a stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_requests_for_an_unknown_harness_answer_false() {
    let (_dir, d) = dispatcher();
    let stop = Request::Runner(RunnerRequest::Stop {
        harness_id: "nope".into(),
    });
    assert_eq!(json_of(d.dispatch(stop, None).await), json!(false));
    for attach_id in [None, Some(3)] {
        let detach = Request::Runner(RunnerRequest::Detach {
            harness_id: "nope".into(),
            attach_id,
        });
        assert_eq!(json_of(d.dispatch(detach, None).await), json!(false));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_session_report_is_refused_like_a_bad_argument() {
    let (_dir, d) = dispatcher();
    let err = d
        .dispatch(
            Request::Runner(RunnerRequest::SessionReport {
                room_id: "r".into(),
                harness_id: "h".into(),
                report: json!({"kind": "nonsense"}),
            }),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.starts_with("invalid args `report` for command `harness_session_report`: "),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pty_requests_for_an_unknown_pty() {
    let (_dir, d) = dispatcher();
    let write = Request::Pty(PtyRequest::Write {
        id: "nope".into(),
        data: "x".into(),
        attach_id: None,
    });
    assert_eq!(
        d.dispatch(write, None).await.unwrap_err(),
        "pty_write: no pty with id nope"
    );
    let resize = Request::Pty(PtyRequest::Resize {
        id: "nope".into(),
        rows: 24,
        cols: 80,
        attach_id: None,
    });
    assert_eq!(
        d.dispatch(resize, None).await.unwrap_err(),
        "pty_resize: no pty with id nope"
    );
    let redraw = Request::Pty(PtyRequest::RequestRedraw {
        id: "nope".into(),
        attach_id: 1,
    });
    assert_eq!(json_of(d.dispatch(redraw, None).await), json!(false));
    let scan = Request::Pty(PtyRequest::ScanOpencode { id: "nope".into() });
    assert_eq!(json_of(d.dispatch(scan, None).await), Value::Null);
}

#[test]
fn the_sync_requests_complete_under_request_now() {
    one_blocking_slot_runtime().block_on(async {
        let (_dir, d) = dispatcher();
        let link = InProcessLink::new(d);

        let detach = link.request_now(
            Request::Runner(RunnerRequest::Detach {
                harness_id: "nope".into(),
                attach_id: None,
            }),
            None,
        );
        assert_eq!(json_of(detach), json!(false));

        let write = link.request_now(
            Request::Pty(PtyRequest::Write {
                id: "nope".into(),
                data: "x".into(),
                attach_id: None,
            }),
            None,
        );
        assert!(write.unwrap_err().starts_with("pty_write: no pty"));
        let resize = link.request_now(
            Request::Pty(PtyRequest::Resize {
                id: "nope".into(),
                rows: 1,
                cols: 1,
                attach_id: Some(1),
            }),
            None,
        );
        assert!(resize.unwrap_err().starts_with("pty_resize: no pty"));
        let redraw = link.request_now(
            Request::Pty(PtyRequest::RequestRedraw {
                id: "nope".into(),
                attach_id: 1,
            }),
            None,
        );
        assert_eq!(json_of(redraw), json!(false));

        // The async ones would yield, which `request_now` names. Hold the
        // blocking pool so the one poll is always pending (#919).
        let _held = BlockingPoolHeld::new();
        let stop = link.request_now(
            Request::Runner(RunnerRequest::Stop {
                harness_id: "nope".into(),
            }),
            None,
        );
        assert_eq!(stop.unwrap_err(), "runner.stop would yield; use request");
    });
}
