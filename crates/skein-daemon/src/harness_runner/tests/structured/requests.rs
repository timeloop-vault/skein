//! The `structured` request group (#937) through the dispatcher, over the
//! same daemon, runner and fake launcher as the parent module: the daemon's
//! own `StructuredPermissions` is the runner's permission sink here, so a
//! dialog the fake session raises is the one the requests list and answer.

use serde_json::{Value, json};
use skein_proto::request::StructuredRequest;
use skein_proto::structured::PermissionAnswer;
use skein_proto::{Reply, Request};

use super::*;
use crate::dispatch::Dispatcher;
use crate::harness_phase::ActivityPhase;

fn dispatcher(fx: &Fx) -> Arc<Dispatcher> {
    Arc::new(Dispatcher::from_daemon(&fx.daemon))
}

fn permission(id: Value, tool: &str) -> PendingPermission {
    PendingPermission {
        request_id: id,
        tool_call_id: format!("tc-{tool}"),
        title: Some(format!("Run {tool}")),
        tool_name: Some(tool.to_owned()),
        parent_tool_use_id: None,
        options: vec![
            (
                "allow".to_owned(),
                "Allow".to_owned(),
                "allow_once".to_owned(),
            ),
            (
                "reject".to_owned(),
                "Reject".to_owned(),
                "reject_once".to_owned(),
            ),
        ],
    }
}

fn permissions(harness_id: &str) -> Request {
    Request::Structured(StructuredRequest::Permissions {
        harness_id: harness_id.to_owned(),
    })
}

fn answer(harness_id: &str, request_id: Value, outcome: PermissionAnswer) -> Request {
    Request::Structured(StructuredRequest::PermissionAnswer {
        harness_id: harness_id.to_owned(),
        request_id,
        outcome,
    })
}

fn cancel_turn(harness_id: &str) -> Request {
    Request::Structured(StructuredRequest::CancelTurn {
        harness_id: harness_id.to_owned(),
    })
}

fn selected(option_id: &str) -> PermissionAnswer {
    PermissionAnswer::Selected {
        option_id: option_id.to_owned(),
    }
}

async fn json_of(d: &Arc<Dispatcher>, request: Request) -> Value {
    match d.dispatch(request, None).await.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

async fn error_of(d: &Arc<Dispatcher>, request: Request) -> String {
    d.dispatch(request, None).await.unwrap_err()
}

/// A structured harness `h1` with a live fake session.
fn live() -> (Fx, Arc<FakeState>, Arc<Dispatcher>) {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    (fx, state, d)
}

#[tokio::test(flavor = "multi_thread")]
async fn permissions_lists_the_pending_dialogs_oldest_first() {
    let (_fx, state, d) = live();
    assert_eq!(json_of(&d, permissions("h1")).await, json!([]));

    let events = state.events(0);
    events.permission_requested(permission(json!("7"), "Bash"));
    events.permission_requested(permission(json!(7), "Edit"));

    let list = json_of(&d, permissions("h1")).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["requestId"], json!("7"));
    assert_eq!(list[0]["toolName"], "Bash");
    assert_eq!(list[0]["toolCallId"], "tc-Bash");
    assert_eq!(list[0]["title"], "Run Bash");
    assert_eq!(list[0]["options"][0]["optionId"], "allow");
    assert_eq!(list[1]["requestId"], json!(7));
    assert_eq!(list[1]["toolName"], "Edit");
    assert!(list[0].get("agentId").is_none(), "absent, not null");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_raised_by_the_session_opens_the_phase_and_an_answer_reaches_the_handle() {
    let (fx, state, d) = live();
    state
        .events(0)
        .permission_requested(permission(json!(7), "Bash"));
    assert_eq!(
        fx.daemon.phase.get("h1").unwrap().phase,
        ActivityPhase::Permission
    );

    let reply = json_of(&d, answer("h1", json!(7), selected("allow"))).await;
    assert_eq!(reply, Value::Null);
    assert_eq!(
        *state.handle(0).answers.lock(),
        [(json!(7), PermissionOutcome::Selected("allow".into()))]
    );
    assert_eq!(json_of(&d, permissions("h1")).await, json!([]));
    assert_eq!(
        fx.daemon.phase.get("h1").unwrap().phase,
        ActivityPhase::Running
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_outcome_reaches_the_handle_as_cancelled() {
    let (_fx, state, d) = live();
    state
        .events(0)
        .permission_requested(permission(json!(1), "Bash"));
    json_of(&d, answer("h1", json!(1), PermissionAnswer::Cancelled)).await;
    assert_eq!(
        *state.handle(0).answers.lock(),
        [(json!(1), PermissionOutcome::Cancelled)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn answer_errors_carry_their_code_and_keep_the_dialog() {
    let (_fx, state, d) = live();
    state
        .events(0)
        .permission_requested(permission(json!(1), "Bash"));

    let unknown = error_of(&d, answer("h1", json!(2), selected("allow"))).await;
    assert!(unknown.starts_with("unknown_request: "), "{unknown}");

    let invalid = error_of(&d, answer("h1", json!(1), selected("always"))).await;
    assert!(invalid.starts_with("invalid_option: "), "{invalid}");
    assert!(state.handle(0).answers.lock().is_empty());
    assert_eq!(
        json_of(&d, permissions("h1"))
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // The session dies: the dialog is still listed (the runner has not
    // reported the end) but it can no longer be answered.
    state.handle(0).dead.store(true, Ordering::SeqCst);
    let gone = error_of(&d, answer("h1", json!(1), selected("allow"))).await;
    assert!(gone.starts_with("not_running: "), "{gone}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_turn_reaches_the_handle() {
    let (_fx, state, d) = live();
    assert_eq!(json_of(&d, cancel_turn("h1")).await, Value::Null);
    assert_eq!(state.handle(0).cancels.load(Ordering::SeqCst), 1);

    state.handle(0).dead.store(true, Ordering::SeqCst);
    let gone = error_of(&d, cancel_turn("h1")).await;
    assert!(gone.starts_with("not_running: "), "{gone}");
    assert_eq!(state.handle(0).cancels.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pty_harness_is_not_structured() {
    let (fx, _state) = fixture();
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    for request in [
        permissions("h1"),
        answer("h1", json!(1), PermissionAnswer::Cancelled),
        cancel_turn("h1"),
    ] {
        let name = request.name();
        let err = error_of(&d, request).await;
        assert!(err.starts_with("not_structured: "), "{name}: {err}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_harness_that_does_not_exist_is_unknown() {
    let (_fx, _state, d) = live();
    for request in [
        permissions("ghost"),
        answer("ghost", json!(1), PermissionAnswer::Cancelled),
        cancel_turn("ghost"),
    ] {
        let name = request.name();
        let err = error_of(&d, request).await;
        assert!(err.starts_with("unknown_harness: "), "{name}: {err}");
    }
}
