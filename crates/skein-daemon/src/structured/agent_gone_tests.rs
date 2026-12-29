//! "The agent behind the session is gone" (#1150): which errors say so, and
//! the real session over in-memory pipes ending on one, once.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde_json::{Value, json};

use super::agent_gone::{is_agent_gone, log_fields};
use super::events::EndReason;
use super::session::StructuredSession;
use super::session_tests::{Ev, live, next, reply};
use crate::acp::AcpError;
use crate::acp::support::Agent;

/// The error measured from the adapter after its Claude Code died.
const MEASURED: &str =
    "Internal error: The Claude Agent process exited unexpectedly. Please start a new session.";

fn rpc(code: i64, message: &str) -> AcpError {
    AcpError::Rpc {
        code,
        message: message.to_owned(),
    }
}

#[test]
fn only_the_adapters_gone_errors_read_as_agent_gone() {
    let cases = [
        (rpc(-32002, "Resource not found"), true),
        (rpc(-32002, ""), true),
        (rpc(-32603, MEASURED), true),
        (rpc(-32603, "PROCESS EXITED UNEXPECTEDLY"), true),
        (rpc(-32603, "x: Process Exited Unexpectedly (code 1)"), true),
        (rpc(-32603, "session has ended"), true),
        (rpc(-32603, "Internal error: The Session Has Ended."), true),
        (rpc(-32603, "Internal error"), false),
        (rpc(-32603, "the process exited"), false),
        (rpc(-32603, "Authentication required"), false),
        (rpc(-32000, MEASURED), false),
        (rpc(-32602, "session has ended"), false),
        (AcpError::Closed, false),
        (AcpError::Timeout, false),
        (AcpError::Protocol(MEASURED.to_owned()), false),
        (AcpError::Io(MEASURED.to_owned()), false),
        (AcpError::NotPending, false),
    ];
    for (error, gone) in cases {
        assert_eq!(is_agent_gone(&error), gone, "{error:?}");
    }
}

#[test]
fn the_log_fields_never_carry_the_message() {
    const MARKER: &str = "MARKER-account@example.invalid";
    let cases = [
        (rpc(-32603, MARKER), ("rpc", Some(-32603))),
        (rpc(-32002, MARKER), ("rpc", Some(-32002))),
        (AcpError::Protocol(MARKER.to_owned()), ("protocol", None)),
        (AcpError::Io(MARKER.to_owned()), ("io", None)),
        (AcpError::Closed, ("closed", None)),
        (AcpError::Timeout, ("timeout", None)),
        (AcpError::NotPending, ("not_pending", None)),
    ];
    for (error, expected) in cases {
        let fields = log_fields(&error);
        assert_eq!(fields, expected);
        assert!(!format!("{fields:?}").contains(MARKER), "{fields:?}");
    }
}

fn quiet(rx: &Receiver<Ev>) {
    let ev = rx.recv_timeout(Duration::from_millis(300));
    assert!(ev.is_err(), "nothing more, got {ev:?}");
}

/// Send a prompt and answer it with `error`; returns the prompt's id.
fn fail_prompt(agent: &mut Agent, session: &StructuredSession, error: &Value) -> u64 {
    let id = session.send_prompt("go", Vec::new()).unwrap();
    let req = agent.read();
    assert_eq!(req["method"], "session/prompt");
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"], "error": error}));
    id
}

fn expect_failed_prompt(rx: &Receiver<Ev>, id: u64) {
    let ev = next(rx);
    assert!(
        matches!(ev, Ev::Prompt(pid, Err(AcpError::Rpc { .. })) if pid == id),
        "{ev:?}"
    );
}

fn expect_agent_gone_end(rx: &Receiver<Ev>) {
    let ev = next(rx);
    assert!(
        matches!(&ev, Ev::Ended(end)
            if end.reason == EndReason::AgentGone && end.exit_code.is_none()),
        "{ev:?}"
    );
}

/// The turn's end first, then one session end.
fn a_prompt_error_ends_the_session(error: &Value) {
    let (mut agent, session, rx) = live("s1");
    let id = fail_prompt(&mut agent, &session, error);
    expect_failed_prompt(&rx, id);
    expect_agent_gone_end(&rx);
    quiet(&rx);
    assert!(!session.is_live());
    // Neither the adapter's later exit nor the stop adds an end.
    session.stop();
    agent.hang_up();
    quiet(&rx);
}

#[test]
fn the_measured_process_exited_error_ends_the_turn_then_the_session() {
    a_prompt_error_ends_the_session(&json!({"code": -32603, "message": MEASURED}));
}

#[test]
fn a_resource_not_found_prompt_error_ends_the_turn_then_the_session() {
    a_prompt_error_ends_the_session(&json!({"code": -32002,
        "message": "Resource not found", "data": {"sessionId": "s1"}}));
}

#[test]
fn another_prompt_error_leaves_the_session_live_for_the_next_prompt() {
    let (mut agent, session, rx) = live("s1");
    for error in [
        json!({"code": -32000, "message": "Authentication required"}),
        json!({"code": -32603, "message": "Internal error: overloaded"}),
    ] {
        let id = fail_prompt(&mut agent, &session, &error);
        expect_failed_prompt(&rx, id);
        quiet(&rx);
        assert!(session.is_live(), "{error}");
    }
    let id = session.send_prompt("again", Vec::new()).unwrap();
    let req = agent.read();
    reply(&mut agent, &req, &json!({"stopReason": "end_turn"}));
    let ev = next(&rx);
    assert!(
        matches!(&ev, Ev::Prompt(pid, Ok(stop)) if *pid == id && stop == "end_turn"),
        "{ev:?}"
    );
}

#[test]
fn a_cancelled_turn_changes_nothing() {
    let (mut agent, session, rx) = live("s1");
    let id = session.send_prompt("go", Vec::new()).unwrap();
    let req = agent.read();
    session.cancel_turn().unwrap();
    assert_eq!(agent.read()["method"], "session/cancel");
    reply(&mut agent, &req, &json!({"stopReason": "cancelled"}));
    let ev = next(&rx);
    assert!(
        matches!(&ev, Ev::Prompt(pid, Ok(stop)) if *pid == id && stop == "cancelled"),
        "{ev:?}"
    );
    quiet(&rx);
    assert!(session.is_live());
}

#[test]
fn a_second_agent_gone_error_does_not_end_the_session_again() {
    let (mut agent, session, rx) = live("s1");
    let error = json!({"code": -32603, "message": MEASURED});
    let id = fail_prompt(&mut agent, &session, &error);
    expect_failed_prompt(&rx, id);
    expect_agent_gone_end(&rx);

    // The adapter is still there and answers the same way.
    let id = fail_prompt(&mut agent, &session, &error);
    expect_failed_prompt(&rx, id);
    assert!(session.end_if_agent_gone(&rpc(-32002, "Resource not found")));
    quiet(&rx);
}

fn set_failing(
    agent: &mut Agent,
    session: &StructuredSession,
    code: i64,
    message: &str,
) -> AcpError {
    std::thread::scope(|scope| {
        let call = scope.spawn(|| session.set_config_option("model", "haiku"));
        let req = agent.read();
        assert_eq!(req["method"], "session/set_config_option");
        agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
            "error": {"code": code, "message": message}}));
        call.join().unwrap().expect_err("an error reply")
    })
}

#[test]
fn an_agent_gone_config_error_ends_the_session_and_reaches_the_caller() {
    let (mut agent, session, rx) = live("s1");
    assert_eq!(
        set_failing(&mut agent, &session, -32602, "Invalid params"),
        rpc(-32602, "Invalid params")
    );
    quiet(&rx);
    assert!(session.is_live());

    assert_eq!(
        set_failing(&mut agent, &session, -32603, MEASURED),
        rpc(-32603, MEASURED)
    );
    expect_agent_gone_end(&rx);
    quiet(&rx);
    assert!(!session.is_live());
}
