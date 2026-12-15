//! Dispatcher tests for the daemon group (#798): status and stop.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use skein_proto::request::DaemonRequest;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{ClientStream, Dispatcher};
use crate::harness_runner::EnsureRequest;
use crate::stream_sink::StreamSink;

struct UnitSink;

impl StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn status() -> Request {
    Request::Daemon(DaemonRequest::Status)
}

fn stop() -> Request {
    Request::Daemon(DaemonRequest::Stop)
}

#[cfg(windows)]
const SHELL: &str = "cmd.exe";
#[cfg(not(windows))]
const SHELL: &str = "sh";

/// A dispatcher whose store holds room `r1` with one running stand-in shell
/// harness `h1`. Stop it with [`stop_shell`].
fn with_running_harness(dir: &TempDir) -> Arc<Dispatcher> {
    let d = test_dispatcher(&dir.path().join("data"));
    // The worker's own starts would race the explicit one below.
    d.harness_runner.pause_worker(true);
    crate::rooms::load_rooms(&d.db, &d.rooms).unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "Room One", "task": "", "status": "idle", "badge": 0,
        "activeHarnessId": "h1", "cwd": work.to_string_lossy(),
        "harnesses": [{
            "id": "h1", "kind": "byoh", "name": "Shell", "status": "idle",
            "model": "", "tokens": "0", "cmd": [SHELL],
        }],
    }))
    .unwrap();
    let out = d
        .rooms
        .apply(
            "test",
            vec![skein_proto::room_mutations::RoomMutation::CreateRoom { room }],
        )
        .unwrap();
    assert!(out.skipped.is_empty(), "{:?}", out.skipped);
    d.harness_runner
        .ensure_running(
            &EnsureRequest {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                rows: 24,
                cols: 80,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch: None,
                run_shell: None,
                initiator: skein_proto::harness_started::StartInitiator::View,
            },
            None,
        )
        .unwrap();
    d
}

fn stop_shell(d: &Dispatcher) {
    d.harness_runner.stop_harness("h1");
}

fn running_json() -> Value {
    json!([{
        "harnessId": "h1",
        "roomId": "r1",
        "roomName": "Room One",
        "harnessName": "Shell",
        "kind": "byoh",
    }])
}

#[tokio::test(flavor = "multi_thread")]
async fn status_lists_what_is_running() {
    let dir = TempDir::new().unwrap();
    let d = with_running_harness(&dir);
    let reply = json_of(d.dispatch(status(), None).await);
    stop_shell(&d);
    assert_eq!(reply["pid"], json!(std::process::id()));
    assert_eq!(reply["running"], running_json());
}

#[tokio::test(flavor = "multi_thread")]
async fn status_of_an_idle_daemon_lists_nothing() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let reply = json_of(d.dispatch(status(), None).await);
    assert_eq!(reply["running"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_replies_with_the_snapshot_and_fires_the_listener() {
    let dir = TempDir::new().unwrap();
    let d = with_running_harness(&dir);
    let mut listener = d.lifecycle.listen();
    assert!(!d.lifecycle.is_stopping());

    let reply = json_of(d.dispatch(stop(), None).await);
    // The dispatcher only asks: nothing was stopped by the reply itself.
    let still_running = d.harness_runner.live_harnesses().len();
    stop_shell(&d);

    assert_eq!(reply["running"], running_json());
    assert_eq!(reply["pid"], json!(std::process::id()));
    assert_eq!(still_running, 1);
    assert!(d.lifecycle.is_stopping());
    let reason = tokio::time::timeout(Duration::from_secs(5), listener.requested())
        .await
        .expect("the listener fires");
    assert_eq!(reason, "stop request");
}

#[tokio::test(flavor = "multi_thread")]
async fn perf_spans_drain_the_daemon_aggregates() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    // The statics are process-wide and other tests record into them, so
    // only a lower bound holds.
    crate::perf_spans::REVIEW_DISCOVERY_BATCH.record(Duration::from_micros(700));
    let reply = json_of(
        d.dispatch(Request::Daemon(DaemonRequest::PerfSpans), None)
            .await,
    );
    let spans = reply.as_array().unwrap();
    assert_eq!(spans[0]["name"], "reviewDiscovery.batch");
    assert!(spans[0]["count"].as_u64().unwrap() >= 1);
    assert!(spans[0]["maxUs"].as_u64().unwrap() >= 700);
    assert_eq!(spans[1]["name"], "pty.chunkSend");
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_with_no_listener_is_an_error_and_stops_nothing() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let err = d.dispatch(stop(), None).await.unwrap_err();
    assert_eq!(
        err,
        "this daemon is embedded in the app and cannot be stopped by request"
    );
    assert!(!d.lifecycle.is_stopping());
}

#[tokio::test(flavor = "multi_thread")]
async fn status_and_stop_refuse_a_stream() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let mut listener = d.lifecycle.listen();
    for (request, name) in [(status(), "daemon.status"), (stop(), "daemon.stop")] {
        let err = d
            .dispatch(request, Some(ClientStream::Unit(Box::new(UnitSink))))
            .await
            .unwrap_err();
        assert_eq!(err, format!("{name} does not take a stream"));
    }
    assert!(!d.lifecycle.is_stopping(), "a refused stop asked nothing");
    let waited = tokio::time::timeout(Duration::from_millis(100), listener.requested()).await;
    assert!(waited.is_err());
}
