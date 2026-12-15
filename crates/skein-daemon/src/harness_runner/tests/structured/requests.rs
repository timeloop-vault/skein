//! The `structured` request group (#937) through the dispatcher, over the
//! same daemon, runner and fake launcher as the parent module: the daemon's
//! own `StructuredPermissions` is the runner's permission sink here, so a
//! dialog the fake session raises is the one the requests list and answer.

use serde_json::{Value, json};
use skein_proto::harness_update::{ConfigOption, HarnessUpdate};
use skein_proto::request::StructuredRequest;
use skein_proto::structured::{PermissionAnswer, StructuredStreamItem};
use skein_proto::{Reply, Request};

use super::*;
use crate::dispatch::Dispatcher;
use crate::harness_phase::ActivityPhase;
use crate::harness_runner::SetConfigError;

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

fn set_option(harness_id: &str, config_id: &str, value: &str) -> Request {
    Request::Structured(StructuredRequest::SetConfigOption {
        harness_id: harness_id.to_owned(),
        config_id: config_id.to_owned(),
        value: value.to_owned(),
    })
}

fn model_option(current: &str) -> ConfigOption {
    ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: None,
        current_value: current.into(),
        options: Vec::new(),
    }
}

/// Every update the stream carried, with its seq.
fn updates(seen: &super::stream::Seen) -> Vec<(u64, HarnessUpdate)> {
    seen.lock()
        .iter()
        .filter_map(|i| match i {
            StructuredStreamItem::Update { seq, update } => Some((*seq, update.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn set_config_option_publishes_the_adapters_list_to_the_stream() {
    let (fx, state) = structured_fixture();
    let seen = super::stream::watch(&fx);
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    let before = super::stream::seqs(&seen);
    *state.handle(0).config_reply.lock() = Some(Ok(Some(vec![model_option("haiku")])));

    assert_eq!(
        json_of(&d, set_option("h1", "model", "haiku")).await,
        Value::Null
    );
    assert_eq!(
        *state.handle(0).config_sets.lock(),
        [("model".to_owned(), "haiku".to_owned())]
    );
    let all = updates(&seen);
    let (seq, update) = all.last().unwrap();
    assert_eq!(*seq, before.last().unwrap() + 1);
    assert_eq!(
        *update,
        HarnessUpdate::ConfigOptionUpdate {
            config_options: vec![model_option("haiku")]
        }
    );
}

#[test]
fn a_reply_that_lands_after_a_restart_is_not_logged_and_is_not_running() {
    let (fx, state) = structured_fixture();
    let seen = super::stream::watch(&fx);
    fx.runner().reconcile_now();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let old = state.handle(0);
    *old.config_gate.lock() = Some((started_tx, release_rx));
    *old.config_reply.lock() = Some(Ok(Some(vec![model_option("haiku")])));

    let runner = Arc::clone(fx.runner());
    let call =
        std::thread::spawn(move || runner.structured_set_config_option("h1", "model", "haiku"));
    started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    let before = seen.lock().len();
    release_tx.send(()).unwrap();

    assert_eq!(call.join().unwrap(), Err(SetConfigError::NoSession));
    assert!(
        updates(&seen)
            .iter()
            .all(|(_, u)| !matches!(u, HarnessUpdate::ConfigOptionUpdate { .. }))
    );
    assert_eq!(seen.lock().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_option_list_reply_publishes_nothing_and_succeeds() {
    let (fx, state) = structured_fixture();
    let seen = super::stream::watch(&fx);
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    let before = seen.lock().len();
    *state.handle(0).config_reply.lock() = Some(Ok(Some(Vec::new())));

    assert_eq!(
        json_of(&d, set_option("h1", "model", "haiku")).await,
        Value::Null
    );
    assert_eq!(seen.lock().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn set_config_option_refuses_the_agent_and_sends_nothing() {
    let (fx, state) = structured_fixture();
    let seen = super::stream::watch(&fx);
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    let before = seen.lock().len();

    let err = error_of(&d, set_option("h1", "agent", "x")).await;
    assert_eq!(err, "owned_option: the agent is set on the harness record");
    assert!(state.handle(0).config_sets.lock().is_empty());
    assert_eq!(seen.lock().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn set_config_option_rejection_carries_the_message_and_publishes_nothing() {
    let (fx, state) = structured_fixture();
    let seen = super::stream::watch(&fx);
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    let before = seen.lock().len();
    *state.handle(0).config_reply.lock() = Some(Err(AcpError::Rpc {
        code: -32602,
        message: "Invalid params: Model 'x' not found".to_owned(),
    }));

    let err = error_of(&d, set_option("h1", "model", "x")).await;
    assert_eq!(err, "rejected: Invalid params: Model 'x' not found");
    assert_eq!(seen.lock().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn set_config_option_on_a_dead_session_is_not_running() {
    let (_fx, state, d) = live();
    state.handle(0).dead.store(true, Ordering::SeqCst);
    let gone = error_of(&d, set_option("h1", "model", "haiku")).await;
    assert!(gone.starts_with("not_running: "), "{gone}");
    assert!(state.handle(0).config_sets.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn set_config_option_on_a_pty_or_unknown_harness_answers_like_cancel() {
    let (fx, _state) = fixture();
    fx.runner().reconcile_now();
    let d = dispatcher(&fx);
    let err = error_of(&d, set_option("h1", "model", "x")).await;
    assert!(err.starts_with("not_structured: "), "{err}");
    let err = error_of(&d, set_option("ghost", "model", "x")).await;
    assert!(err.starts_with("unknown_harness: "), "{err}");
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
