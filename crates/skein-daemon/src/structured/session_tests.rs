use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use super::events::{Core, EndReason, PendingPermission, SessionEnd, SessionEvents};
use super::session::{Open, PERMISSION_MODE, SessionError, StructuredSession};
use crate::acp::support::{Agent, WAIT};
use crate::acp::{AcpError, ElicitationRequest, PermissionOutcome};

#[derive(Debug)]
pub(super) enum Ev {
    Permission(PendingPermission),
    Cancelled(Value),
    Prompt(u64, Result<String, AcpError>),
    Update(String),
    HistoryReplayed,
    Ended(SessionEnd),
}

/// The flag is what `permission_requested` answers.
struct Rec(std::sync::Mutex<Sender<Ev>>, bool);

impl SessionEvents for Rec {
    fn permission_requested(&self, p: PendingPermission) -> bool {
        self.send(Ev::Permission(p));
        self.1
    }
    fn permission_cancelled(&self, id: &Value) {
        self.send(Ev::Cancelled(id.clone()));
    }
    fn elicitation_requested(&self, _: &ElicitationRequest) -> bool {
        self.1
    }
    fn elicitation_cancelled(&self, _: &Value) {}
    fn prompt_finished(&self, id: u64, result: Result<String, AcpError>) {
        self.send(Ev::Prompt(id, result));
    }
    fn update(&self, tag: &str, _update: &Value) {
        self.send(Ev::Update(tag.into()));
    }
    fn history_replayed(&self) {
        self.send(Ev::HistoryReplayed);
    }
    fn ended(&self, end: SessionEnd) {
        self.send(Ev::Ended(end));
    }
}

impl Rec {
    fn send(&self, ev: Ev) {
        let _ = self.0.lock().unwrap().send(ev);
    }
}

/// A core that records what it reports, and takes every permission request.
pub(super) fn recorder() -> (Arc<Core>, Receiver<Ev>) {
    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Rec(std::sync::Mutex::new(tx), true)));
    (core, rx)
}

type Started = JoinHandle<Result<StructuredSession, SessionError>>;

fn begin(
    resume: Option<&'static str>,
    plugin_dir: Option<&'static str>,
) -> (Agent, Started, Receiver<Ev>) {
    begin_taking(resume, plugin_dir, true)
}

fn begin_taking(
    resume: Option<&'static str>,
    plugin_dir: Option<&'static str>,
    takes_permissions: bool,
) -> (Agent, Started, Receiver<Ev>) {
    let (reader, writer, agent) = Agent::pipes();
    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Rec(std::sync::Mutex::new(tx), takes_permissions)));
    let handle = std::thread::spawn(move || {
        let open = Open {
            cwd: Path::new("/work/room"),
            resume,
            plugin_dir: plugin_dir.map(Path::new),
            agent: None,
        };
        StructuredSession::start_over(&core, None, reader, writer, &open)
    });
    (agent, handle, rx)
}

pub(super) fn reply(agent: &mut Agent, req: &Value, result: &Value) {
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": result}));
}

fn expect_initialize(agent: &mut Agent) {
    let req = agent.read();
    assert_eq!(req["method"], "initialize");
    assert_eq!(req["params"]["clientInfo"]["name"], "skein");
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

/// A started new session, ready for events.
pub(super) fn live(agent_session: &str) -> (Agent, StructuredSession, Receiver<Ev>) {
    let (mut agent, handle, rx) = begin(None, None);
    expect_initialize(&mut agent);
    let req = agent.read();
    reply(&mut agent, &req, &json!({"sessionId": agent_session}));
    expect_set_mode(&mut agent, agent_session);
    let session = handle.join().unwrap().expect("started");
    (agent, session, rx)
}

pub(super) fn next(rx: &Receiver<Ev>) -> Ev {
    rx.recv_timeout(WAIT).expect("an event")
}

#[test]
fn new_session_params_and_the_adapters_session_id() {
    let (mut agent, handle, _rx) = begin(None, Some("/plugins/skein"));
    expect_initialize(&mut agent);
    let req = agent.read();
    assert_eq!(req["method"], "session/new");
    assert_eq!(
        req["params"],
        json!({
            "cwd": "/work/room",
            "mcpServers": [],
            "configOptions": [{"configId": "mode", "value": "default"}],
            "_meta": {"claudeCode": {"options": {
                "plugins": [{"type": "local", "path": "/plugins/skein"}]
            }}},
        })
    );
    reply(&mut agent, &req, &json!({"sessionId": "adapter-picked"}));
    expect_set_mode(&mut agent, "adapter-picked");
    let session = handle.join().unwrap().expect("started");
    assert_eq!(session.session_id(), "adapter-picked");
    assert!(session.is_live());
    assert_eq!(session.pid(), None);
}

#[test]
fn no_plugin_dir_means_no_meta() {
    let (mut agent, handle, _rx) = begin(None, None);
    expect_initialize(&mut agent);
    let req = agent.read();
    assert!(req["params"].get("_meta").is_none(), "{req}");
    reply(&mut agent, &req, &json!({"sessionId": "s"}));
    expect_set_mode(&mut agent, "s");
    handle.join().unwrap().expect("started");
}

#[test]
fn resume_uses_session_load_then_forces_the_mode() {
    let (mut agent, handle, _rx) = begin(Some("old-id"), Some("/plugins/skein"));
    expect_initialize(&mut agent);
    let req = agent.read();
    assert_eq!(req["method"], "session/load");
    assert_eq!(
        req["params"],
        json!({
            "sessionId": "old-id",
            "cwd": "/work/room",
            "mcpServers": [],
            "_meta": {"claudeCode": {"options": {
                "plugins": [{"type": "local", "path": "/plugins/skein"}]
            }}},
        })
    );
    reply(&mut agent, &req, &json!({}));
    // No session/new: the next message is the mode.
    expect_set_mode(&mut agent, "old-id");
    let session = handle.join().unwrap().expect("started");
    assert_eq!(session.session_id(), "old-id");
}

fn send_update(agent: &mut Agent, tag: &str) {
    agent.send(&json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": "old-id", "update": {"sessionUpdate": tag}}}));
}

/// The events up to now, as short names.
fn drain(rx: &Receiver<Ev>) -> Vec<String> {
    std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(300)).ok())
        .map(|ev| match ev {
            Ev::Update(tag) => tag,
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_load_reply_divides_the_replayed_history_from_live_updates() {
    let (mut agent, handle, rx) = begin(Some("old-id"), None);
    expect_initialize(&mut agent);
    let req = agent.read();
    send_update(&mut agent, "user_message_chunk");
    send_update(&mut agent, "agent_message_chunk");
    reply(&mut agent, &req, &json!({}));
    send_update(&mut agent, "available_commands_update");
    expect_set_mode(&mut agent, "old-id");
    let _session = handle.join().unwrap().expect("started");
    assert_eq!(
        drain(&rx),
        [
            "user_message_chunk",
            "agent_message_chunk",
            "HistoryReplayed",
            "available_commands_update"
        ]
    );
}

#[test]
fn a_permission_request_before_the_session_reply_is_cancelled_and_the_start_completes() {
    let (mut agent, handle, rx) = begin_taking(None, None, false);
    expect_initialize(&mut agent);
    let req = agent.read();
    agent.send(
        &json!({"jsonrpc": "2.0", "id": "early", "method": "session/request_permission",
        "params": {"sessionId": "s", "toolCall": {"toolCallId": "tc1"}, "options": []}}),
    );
    // The session/new reply is still outstanding when the answer arrives.
    assert_eq!(
        agent.read(),
        json!({"jsonrpc": "2.0", "id": "early", "result": {"outcome": {"outcome": "cancelled"}}})
    );
    reply(&mut agent, &req, &json!({"sessionId": "s"}));
    expect_set_mode(&mut agent, "s");
    let session = handle.join().unwrap().expect("started");
    assert!(session.is_live());
    assert!(matches!(next(&rx), Ev::Permission(p) if p.tool_call_id == "tc1"));
}

#[test]
fn a_refused_load_fails_the_start_and_marks_no_history() {
    let (mut agent, handle, rx) = begin(Some("old-id"), None);
    expect_initialize(&mut agent);
    let req = agent.read();
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
        "error": {"code": -32002, "message": "Resource not found"}}));
    let err = handle.join().unwrap().err().expect("fails");
    assert!(
        matches!(err, SessionError::Acp("resume the conversation", _)),
        "{err:?}"
    );
    assert_eq!(drain(&rx), Vec::<String>::new());
}

#[test]
fn initialize_failure_closes_the_transport_and_reports_nothing() {
    let (mut agent, handle, rx) = begin(None, None);
    let req = agent.read();
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
        "error": {"code": -32000, "message": "secret body"}}));
    let err = handle.join().unwrap().err().expect("fails");
    let msg = err.user_message();
    assert!(msg.contains("start the adapter"), "{msg}");
    assert!(!msg.contains("secret"), "{msg}");
    // The writer is closed: the agent sees end of input.
    assert!(agent.try_read().is_none());
    agent.hang_up();
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn session_failure_is_an_error_with_a_user_message() {
    let (mut agent, handle, rx) = begin(None, None);
    expect_initialize(&mut agent);
    let req = agent.read();
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
        "error": {"code": -32603, "message": "Authentication required"}}));
    let err = handle.join().unwrap().err().expect("fails");
    assert!(
        matches!(err, SessionError::Acp("open a session", _)),
        "{err:?}"
    );
    assert!(!err.user_message().contains("Authentication"));
    assert!(agent.try_read().is_none(), "transport closed");
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "no ended"
    );
}

#[test]
fn set_mode_failure_fails_the_start() {
    let (mut agent, handle, _rx) = begin(None, None);
    expect_initialize(&mut agent);
    let req = agent.read();
    reply(&mut agent, &req, &json!({"sessionId": "s"}));
    let req = agent.read();
    agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
        "error": {"code": -32602, "message": "bad mode"}}));
    let err = handle.join().unwrap().err().expect("fails");
    assert!(matches!(
        err,
        SessionError::Acp("set the permission mode", _)
    ));
}

#[test]
fn permission_request_carries_tool_and_parent_and_answers() {
    let (mut agent, session, rx) = live("s1");
    agent.send(
        &json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission",
        "params": {"sessionId": "s1",
            "toolCall": {"toolCallId": "tc1", "title": "Run ls",
                "_meta": {"claudeCode": {"toolName": "Bash", "parentToolUseId": "toolu_9"}}},
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}}),
    );
    let Ev::Permission(p) = next(&rx) else {
        panic!("permission expected")
    };
    assert_eq!(p.request_id, json!(7));
    assert_eq!(p.tool_call_id, "tc1");
    assert_eq!(p.title.as_deref(), Some("Run ls"));
    assert_eq!(p.tool_name.as_deref(), Some("Bash"));
    assert_eq!(p.parent_tool_use_id.as_deref(), Some("toolu_9"));
    assert_eq!(
        p.options[0],
        ("allow".into(), "Allow".into(), "allow_once".into())
    );
    session
        .answer_permission(&p.request_id, &PermissionOutcome::Selected("allow".into()))
        .unwrap();
    let msg = agent.read();
    assert_eq!(msg["id"], 7);
    assert_eq!(msg["result"]["outcome"]["optionId"], "allow");
}

#[test]
fn a_withdrawn_permission_is_reported() {
    let (mut agent, _session, rx) = live("s1");
    agent.send(
        &json!({"jsonrpc": "2.0", "id": "p-1", "method": "session/request_permission",
        "params": {"sessionId": "s1", "toolCall": {"toolCallId": "t"}, "options": []}}),
    );
    assert!(matches!(next(&rx), Ev::Permission(_)));
    agent.send(&json!({"jsonrpc": "2.0", "method": "$/cancel_request",
        "params": {"requestId": "p-1"}}));
    let Ev::Cancelled(id) = next(&rx) else {
        panic!("cancel expected")
    };
    assert_eq!(id, json!("p-1"));
}

#[test]
fn prompt_text_goes_out_unchanged_and_finishes() {
    let (mut agent, session, rx) = live("s1");
    let text = "line one\nline two\n\n  indented";
    let id = session.send_prompt(text, Vec::new()).unwrap();
    let req = agent.read();
    assert_eq!(req["method"], "session/prompt");
    assert_eq!(req["params"]["sessionId"], "s1");
    assert_eq!(req["params"]["prompt"][0]["text"], text);
    agent.send(&json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk"}}}));
    reply(&mut agent, &req, &json!({"stopReason": "end_turn"}));
    assert!(matches!(next(&rx), Ev::Update(t) if t == "agent_message_chunk"));
    let Ev::Prompt(pid, result) = next(&rx) else {
        panic!("prompt expected")
    };
    assert_eq!((pid, result), (id, Ok("end_turn".to_owned())));
}

#[test]
fn the_start_snapshot_reports_the_mode_the_session_was_set_to() {
    let (mut agent, handle, _rx) = begin(Some("s1"), None);
    expect_initialize(&mut agent);
    let req = agent.read();
    assert_eq!(req["method"], "session/load");
    reply(
        &mut agent,
        &req,
        &json!({"configOptions": [{
            "id": "mode", "name": "Mode", "type": "select",
            "currentValue": "bypassPermissions",
            "options": [{"value": "default", "name": "Default"},
                        {"value": "bypassPermissions", "name": "Bypass"}]
        }]}),
    );
    expect_set_mode(&mut agent, "s1");
    let session = handle.join().unwrap().expect("started");
    assert_eq!(session.initial_config_options()[0].current_value, "default");
}

#[test]
fn cancel_turn_sends_session_cancel() {
    let (mut agent, session, _rx) = live("s1");
    session.cancel_turn().unwrap();
    let msg = agent.read();
    assert_eq!(msg["method"], "session/cancel");
    assert_eq!(msg["params"]["sessionId"], "s1");
}

#[test]
fn set_config_option_sends_its_request_and_returns_the_parsed_list() {
    let (mut agent, session, _rx) = live("s1");
    let list = std::thread::scope(|scope| {
        let call = scope.spawn(|| session.set_config_option("model", "haiku"));
        let req = agent.read();
        assert_eq!(req["method"], "session/set_config_option");
        assert_eq!(
            req["params"],
            json!({"sessionId": "s1", "configId": "model", "value": "haiku"})
        );
        reply(
            &mut agent,
            &req,
            &json!({"configOptions": [{
                "id": "model", "name": "Model", "type": "select",
                "currentValue": "haiku",
                "options": [{"value": "haiku", "name": "Haiku"}]
            }]}),
        );
        call.join().unwrap()
    });
    let list = list.unwrap().expect("a list");
    assert_eq!(list[0].id, "model");
    assert_eq!(list[0].current_value, "haiku");

    // An error reply is the adapter's, not a transport failure.
    let err = std::thread::scope(|scope| {
        let call = scope.spawn(|| session.set_config_option("model", "nope"));
        let req = agent.read();
        agent.send(&json!({"jsonrpc": "2.0", "id": req["id"],
            "error": {"code": -32602, "message": "Invalid params"}}));
        call.join().unwrap()
    });
    assert!(matches!(err, Err(AcpError::Rpc { code: -32602, .. })));
}

#[test]
fn agent_eof_ends_the_session_once() {
    let (mut agent, session, rx) = live("s1");
    agent.hang_up();
    let Ev::Ended(end) = next(&rx) else {
        panic!("ended expected")
    };
    assert_eq!(end.reason, EndReason::Disconnected);
    // A later stop adds nothing.
    session.stop();
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(!session.is_live());
}

#[test]
fn stop_ends_once_and_is_idempotent() {
    let (mut agent, session, rx) = live("s1");
    session.stop();
    session.stop();
    let Ev::Ended(end) = next(&rx) else {
        panic!("ended expected")
    };
    assert_eq!(end.reason, EndReason::Stopped);
    assert!(agent.try_read().is_none(), "stdin closed");
    agent.hang_up();
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "only once"
    );
    assert!(!session.is_live());
    assert!(session.send_prompt("x", Vec::new()).is_err());
}

#[test]
fn an_end_during_start_is_delivered_when_start_succeeds_and_dropped_when_not() {
    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Rec(std::sync::Mutex::new(tx), true)));
    core.end(Some(3), EndReason::Exited);
    core.end(None, EndReason::Disconnected);
    assert!(rx.try_recv().is_err(), "held while starting");
    core.arm();
    let Ev::Ended(end) = rx.try_recv().unwrap() else {
        panic!("ended")
    };
    assert_eq!(end.exit_code, Some(3));
    assert!(rx.try_recv().is_err());

    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Rec(std::sync::Mutex::new(tx), true)));
    core.end(Some(1), EndReason::Exited);
    core.abandon();
    core.arm();
    assert!(rx.try_recv().is_err());
}

/// A writer that says when a large write begins, so a test knows the
/// session's writer is held by it, and then writes into the pipe as usual.
struct Announcing {
    inner: std::io::PipeWriter,
    started: Sender<()>,
}

impl std::io::Write for Announcing {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() > (1 << 20) {
            let _ = self.started.send(());
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// The adapter stops reading its stdin and a prompt larger than the pipe
/// leaves a write stuck holding the session's writer. `stop` must neither
/// wait for that write nor lose its `ended`: the graceful close is skipped
/// (`CloseableWriter::close` uses `try_lock`) and the session still ends,
/// once, as `Stopped`. Dropping the agent's end afterwards breaks the pipe,
/// which is what lets the stuck write, and so the test's thread, finish.
#[test]
fn stop_returns_and_ends_once_while_a_write_is_stuck_on_a_full_pipe() {
    let (reader, writer, mut agent) = Agent::pipes();
    let (started, write_began) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    let core = Core::new(Arc::new(Rec(std::sync::Mutex::new(tx), true)));
    let handle = std::thread::spawn(move || {
        let open = Open {
            cwd: Path::new("/work/room"),
            resume: None,
            plugin_dir: None,
            agent: None,
        };
        let writer = Announcing {
            inner: writer,
            started,
        };
        StructuredSession::start_over(&core, None, reader, writer, &open)
    });
    expect_initialize(&mut agent);
    let req = agent.read();
    reply(&mut agent, &req, &json!({"sessionId": "s1"}));
    expect_set_mode(&mut agent, "s1");
    let session = Arc::new(handle.join().unwrap().expect("started"));

    // The agent reads nothing from here on: 4 MiB cannot fit in any pipe.
    let sender = {
        let session = Arc::clone(&session);
        std::thread::spawn(move || session.send_prompt(&"x".repeat(4 << 20), Vec::new()))
    };
    write_began
        .recv_timeout(WAIT)
        .expect("the large write began");

    let (stop_done, stop_returned) = mpsc::channel();
    let stop_thread = {
        let session = Arc::clone(&session);
        std::thread::spawn(move || {
            session.stop();
            let _ = stop_done.send(());
        })
    };
    let returned = stop_returned.recv_timeout(WAIT);
    // Release the stuck write whatever happened, so no thread outlives the test.
    drop(agent);
    returned.expect("stop returned although a write holds the writer");
    stop_thread.join().unwrap();
    let sent = sender.join().unwrap();

    let Ev::Ended(end) = next(&rx) else {
        panic!("ended expected")
    };
    assert_eq!(end.reason, EndReason::Stopped);
    // The stuck prompt fails once: by the send's error, or by one failed
    // `Prompt` when the reader saw the agent go first. Nothing else may end.
    let mut later = Vec::new();
    while let Ok(ev) = rx.recv_timeout(Duration::from_millis(300)) {
        later.push(ev);
    }
    match (sent, later.as_slice()) {
        (Err(_), []) => {}
        (Ok(id), [Ev::Prompt(reported, Err(_))]) => assert_eq!(*reported, id),
        (sent, later) => panic!("sent {sent:?}, then: {later:?}"),
    }
    assert!(!session.is_live());
}
