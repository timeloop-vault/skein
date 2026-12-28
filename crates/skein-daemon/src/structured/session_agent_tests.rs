//! The requested agent of a structured claude session (#937): what is sent in
//! `_meta.claudeCode.options`, and the start failing when the adapter's reply
//! does not report that agent as active.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use super::events::{Core, PendingPermission, SessionEnd, SessionEvents};
use super::session::{Open, PERMISSION_MODE, SessionError, StructuredSession};
use crate::acp::support::Agent;
use crate::acp::{AcpError, ElicitationRequest};

/// Reports only `ended`: a failing start must send none.
struct Ended(std::sync::Mutex<Sender<()>>);

impl SessionEvents for Ended {
    fn permission_requested(&self, _: PendingPermission) -> bool {
        true
    }
    fn permission_cancelled(&self, _: &Value) {}
    fn elicitation_requested(&self, _: &ElicitationRequest) -> bool {
        true
    }
    fn elicitation_cancelled(&self, _: &Value) {}
    fn prompt_finished(&self, _: u64, _: Result<String, AcpError>) {}
    fn update(&self, _: &str, _: &Value) {}
    fn history_replayed(&self) {}
    fn ended(&self, _: SessionEnd) {
        let _ = self.0.lock().unwrap().send(());
    }
}

type Started = JoinHandle<Result<StructuredSession, SessionError>>;

fn begin(
    resume: Option<&'static str>,
    plugin_dir: Option<&'static str>,
    agent: Option<&'static str>,
) -> (Agent, Started, Receiver<()>) {
    let (reader, writer, agent_end) = Agent::pipes();
    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Ended(std::sync::Mutex::new(tx))));
    let handle = std::thread::spawn(move || {
        let open = Open {
            cwd: Path::new("/work/room"),
            resume,
            plugin_dir: plugin_dir.map(Path::new),
            agent,
        };
        StructuredSession::start_over(&core, None, reader, writer, &open)
    });
    (agent_end, handle, rx)
}

fn reply(agent: &mut Agent, req: &Value, result: &Value) {
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": result}));
}

fn expect_initialize(agent: &mut Agent) {
    let req = agent.read();
    assert_eq!(req["method"], "initialize");
    reply(agent, &req, &json!({"protocolVersion": 1}));
}

fn expect_set_mode(agent: &mut Agent, session_id: &str) {
    let req = agent.read();
    assert_eq!(req["method"], "session/set_mode");
    assert_eq!(
        req["params"],
        json!({"sessionId": session_id, "modeId": PERMISSION_MODE})
    );
    reply(agent, &req, &json!({}));
}

fn agent_option(value: &str) -> Value {
    json!({"id": "agent", "currentValue": value})
}

/// Opens a new session asking for `agent`, answers `session/new` with
/// `result` and returns the sent request and the start's result.
fn new_with_reply(
    agent: Option<&'static str>,
    result: &Value,
) -> (Agent, Value, Started, Receiver<()>) {
    let (mut end, handle, rx) = begin(None, None, agent);
    expect_initialize(&mut end);
    let req = end.read();
    assert_eq!(req["method"], "session/new");
    reply(&mut end, &req, result);
    (end, req, handle, rx)
}

fn assert_not_accepted(end: Agent, handle: Started, rx: &Receiver<()>, requested: &str) {
    assert_start_refused(end, handle, rx, requested, false);
}

fn assert_not_reported(end: Agent, handle: Started, rx: &Receiver<()>, requested: &str) {
    assert_start_refused(end, handle, rx, requested, true);
}

fn assert_start_refused(
    mut end: Agent,
    handle: Started,
    rx: &Receiver<()>,
    requested: &str,
    not_reported: bool,
) {
    let err = handle.join().unwrap().err().expect("fails");
    let msg = err.user_message();
    if not_reported {
        assert!(
            matches!(&err, SessionError::AgentNotReported { requested: r } if r == requested),
            "{err:?}"
        );
        assert_eq!(
            msg,
            format!(
                "The session was not started: the adapter did not report which agent is active, so agent \"{requested}\" could not be confirmed."
            )
        );
    } else {
        assert!(
            matches!(&err, SessionError::AgentNotAccepted { requested: r } if r == requested),
            "{err:?}"
        );
    }
    assert!(msg.contains(requested), "{msg}");
    assert!(!msg.contains('/') && !msg.contains('\\'), "no path: {msg}");
    // No set_mode was sent: the writer is closed, the agent sees end of input.
    assert!(end.try_read().is_none(), "transport closed");
    end.hang_up();
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "no ended"
    );
}

fn options_sent(req: &Value) -> Option<&Value> {
    req["params"]
        .get("_meta")?
        .get("claudeCode")?
        .get("options")
}

#[test]
fn claude_options_plugin_only() {
    let (mut end, handle, _rx) = begin(None, Some("/plugins/skein"), None);
    expect_initialize(&mut end);
    let req = end.read();
    assert_eq!(
        req["params"]["_meta"],
        json!({"claudeCode": {"options": {
            "plugins": [{"type": "local", "path": "/plugins/skein"}]
        }}})
    );
    reply(&mut end, &req, &json!({"sessionId": "s"}));
    expect_set_mode(&mut end, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn claude_options_agent_only() {
    let (mut end, req, handle, _rx) = new_with_reply(
        Some("reviewer"),
        &json!({"sessionId": "s", "configOptions": [agent_option("reviewer")]}),
    );
    assert_eq!(
        req["params"]["_meta"],
        json!({"claudeCode": {"options": {"agent": "reviewer"}}})
    );
    expect_set_mode(&mut end, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn claude_options_plugin_and_agent_share_one_options_object() {
    let (mut end, handle, _rx) = begin(None, Some("/plugins/skein"), Some("reviewer"));
    expect_initialize(&mut end);
    let req = end.read();
    assert_eq!(
        req["params"]["_meta"],
        json!({"claudeCode": {"options": {
            "plugins": [{"type": "local", "path": "/plugins/skein"}],
            "agent": "reviewer",
        }}})
    );
    reply(
        &mut end,
        &req,
        &json!({"sessionId": "s", "configOptions": [agent_option("reviewer")]}),
    );
    expect_set_mode(&mut end, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn claude_options_neither_sends_no_meta() {
    let (mut end, req, handle, _rx) = new_with_reply(None, &json!({"sessionId": "s"}));
    assert!(req["params"].get("_meta").is_none(), "{req}");
    expect_set_mode(&mut end, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn a_confirmed_agent_on_a_new_session_starts_and_then_sets_the_mode() {
    let (mut end, req, handle, _rx) = new_with_reply(
        Some("reviewer"),
        &json!({"sessionId": "s", "configOptions": [
            {"id": "mode", "currentValue": "default"},
            agent_option("reviewer"),
        ]}),
    );
    assert_eq!(options_sent(&req).unwrap()["agent"], "reviewer");
    expect_set_mode(&mut end, "s");
    let session = handle.join().unwrap().expect("started");
    assert_eq!(session.session_id(), "s");
}

#[test]
fn a_confirmed_agent_on_a_resume_starts() {
    let (mut end, handle, _rx) = begin(Some("old-id"), None, Some("reviewer"));
    expect_initialize(&mut end);
    let req = end.read();
    assert_eq!(req["method"], "session/load");
    assert_eq!(options_sent(&req).unwrap()["agent"], "reviewer");
    reply(
        &mut end,
        &req,
        &json!({"configOptions": [agent_option("reviewer")]}),
    );
    expect_set_mode(&mut end, "old-id");
    let session = handle.join().unwrap().expect("started");
    assert_eq!(session.session_id(), "old-id");
}

#[test]
fn an_unconfirmed_agent_on_a_resume_fails_the_start() {
    let (mut end, handle, rx) = begin(Some("old-id"), None, Some("reviewer"));
    expect_initialize(&mut end);
    let req = end.read();
    assert_eq!(req["method"], "session/load");
    reply(
        &mut end,
        &req,
        &json!({"configOptions": [agent_option("default")]}),
    );
    assert_not_accepted(end, handle, &rx, "reviewer");
}

#[test]
fn a_reported_default_for_a_requested_agent_fails_and_closes_the_transport() {
    let (end, _req, handle, rx) = new_with_reply(
        Some("reviewer"),
        &json!({"sessionId": "s", "configOptions": [agent_option("default")]}),
    );
    assert_not_accepted(end, handle, &rx, "reviewer");
}

#[test]
fn a_reply_without_an_agent_entry_fails_the_start() {
    let (end, _req, handle, rx) = new_with_reply(
        Some("reviewer"),
        &json!({"sessionId": "s", "configOptions": [
            {"id": "mode", "currentValue": "default"},
        ]}),
    );
    assert_not_reported(end, handle, &rx, "reviewer");
}

#[test]
fn a_reply_without_config_options_fails_the_start() {
    let (end, _req, handle, rx) = new_with_reply(Some("reviewer"), &json!({"sessionId": "s"}));
    assert_not_reported(end, handle, &rx, "reviewer");
}

#[test]
fn the_lenient_keys_config_id_and_current_value_snake_case_are_accepted() {
    let (mut end, _req, handle, _rx) = new_with_reply(
        Some("reviewer"),
        &json!({"sessionId": "s", "configOptions": [
            {"configId": "agent", "current_value": "reviewer"},
        ]}),
    );
    expect_set_mode(&mut end, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn no_requested_agent_sends_none_and_never_fails_on_the_reply() {
    for result in [
        json!({"sessionId": "s"}),
        json!({"sessionId": "s", "configOptions": [agent_option("default")]}),
    ] {
        let (mut end, req, handle, _rx) = new_with_reply(None, &result);
        assert!(options_sent(&req).is_none(), "{req}");
        expect_set_mode(&mut end, "s");
        handle.join().unwrap().expect("started");
    }
}
