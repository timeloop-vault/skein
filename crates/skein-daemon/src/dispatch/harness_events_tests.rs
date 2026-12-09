//! Dispatcher tests for the harness telemetry and Hermes tail groups (#794).
//! No Claude tail or opencode client is started: these cover the stream
//! rules, the replies for an unknown harness and the sync/async split.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{HarnessEventsRequest, HermesActionsRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::{BlockingPoolHeld, one_blocking_slot_runtime, test_dispatcher};
use super::{ClientStream, Dispatcher};
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_events_opencode::OpencodeEvent;
use crate::stream_sink::StreamSink;
use crate::transport::{DaemonLink, InProcessLink};

struct ClaudeSink;

impl StreamSink<ClaudeEvent> for ClaudeSink {
    fn send(&self, _event: ClaudeEvent) -> Result<(), String> {
        Ok(())
    }
}

struct OpencodeSink;

impl StreamSink<OpencodeEvent> for OpencodeSink {
    fn send(&self, _event: OpencodeEvent) -> Result<(), String> {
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

fn claude_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::ClaudeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        session_id: "s".into(),
        cwd: "w".into(),
        fresh_process: false,
    })
}

fn opencode_attach() -> Request {
    Request::HarnessEvents(HarnessEventsRequest::OpencodeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        cwd: "w".into(),
        port: 1,
        session_id: None,
        sidecar_generation: None,
    })
}

fn hermes_detach() -> Request {
    Request::HermesActions(HermesActionsRequest::Detach {
        harness_id: "nope".into(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn attaches_need_their_own_stream_kind() {
    let (_dir, d) = dispatcher();
    let none = d.dispatch(claude_attach(), None).await.unwrap_err();
    assert_eq!(none, "harnessEvents.claudeAttach needs a stream");
    let wrong = d
        .dispatch(
            claude_attach(),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(wrong, "harnessEvents.claudeAttach needs a claude stream");
    let other = d
        .dispatch(
            claude_attach(),
            Some(ClientStream::Opencode(Box::new(OpencodeSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(other, "harnessEvents.claudeAttach needs a claude stream");

    let none = d.dispatch(opencode_attach(), None).await.unwrap_err();
    assert_eq!(none, "harnessEvents.opencodeAttach needs a stream");
    let wrong = d
        .dispatch(
            opencode_attach(),
            Some(ClientStream::Claude(Box::new(ClaudeSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(
        wrong,
        "harnessEvents.opencodeAttach needs an opencode stream"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_other_requests_refuse_a_stream() {
    let (_dir, d) = dispatcher();
    for (request, name) in [
        (
            HarnessEventsRequest::ClaudeDetach {
                harness_id: "h".into(),
            },
            "harnessEvents.claudeDetach",
        ),
        (
            HarnessEventsRequest::ClaudeReattach {
                harness_id: "h".into(),
            },
            "harnessEvents.claudeReattach",
        ),
        (
            HarnessEventsRequest::OpencodeDetach {
                harness_id: "h".into(),
            },
            "harnessEvents.opencodeDetach",
        ),
    ] {
        let err = d
            .dispatch(
                Request::HarnessEvents(request),
                Some(ClientStream::Claude(Box::new(ClaudeSink))),
            )
            .await
            .unwrap_err();
        assert_eq!(err, format!("{name} does not take a stream"));
    }
    let err = d
        .dispatch(
            hermes_detach(),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "hermesActions.detach does not take a stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn detaching_an_unknown_harness_answers_null() {
    let (_dir, d) = dispatcher();
    for request in [
        HarnessEventsRequest::ClaudeDetach {
            harness_id: "nope".into(),
        },
        HarnessEventsRequest::OpencodeDetach {
            harness_id: "nope".into(),
        },
    ] {
        let r = d.dispatch(Request::HarnessEvents(request), None).await;
        assert_eq!(json_of(r), Value::Null);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hermes_requests_for_an_unknown_harness() {
    let (_dir, d) = dispatcher();
    assert_eq!(
        json_of(d.dispatch(hermes_detach(), None).await),
        Value::Null
    );
    let turn_end = Request::HermesActions(HermesActionsRequest::TurnEnd {
        harness_id: "nope".into(),
    });
    assert_eq!(json_of(d.dispatch(turn_end, None).await), json!(false));
}

#[test]
fn hermes_detach_completes_under_request_now() {
    one_blocking_slot_runtime().block_on(async {
        let (_dir, d) = dispatcher();
        let link = InProcessLink::new(d);
        assert_eq!(
            json_of(link.request_now(hermes_detach(), None)),
            Value::Null
        );
        // The async ones would yield, which `request_now` names.
        let turn_end = link.request_now(
            Request::HermesActions(HermesActionsRequest::TurnEnd {
                harness_id: "nope".into(),
            }),
            None,
        );
        // No tail: the arm answers before it yields.
        assert_eq!(json_of(turn_end), json!(false));
        // Hold the blocking pool so the one poll is always pending (#919).
        let _held = BlockingPoolHeld::new();
        let release = link.request_now(
            Request::HarnessEvents(HarnessEventsRequest::ClaudeDetach {
                harness_id: "nope".into(),
            }),
            None,
        );
        assert_eq!(
            release.unwrap_err(),
            "harnessEvents.claudeDetach would yield; use request"
        );
    });
}
