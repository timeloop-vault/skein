//! The writer thread: an agent that does not read, or cannot be written to.

use std::io::{ErrorKind, PipeReader, PipeWriter, Read, Write, pipe};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use super::support::{Event, Recorder, WAIT};
use super::{
    AcpError, AcpHandler, CloseReason, Connection, ElicitationRequest, PermissionOutcome,
    PermissionRequest,
};

/// How long a call waits for its write in these tests.
const SHORT: Duration = Duration::from_millis(50);
/// For calls that must return without waiting out this.
const LONG: Duration = Duration::from_secs(60);

/// A writer that blocks from its first write until released, then passes
/// every line on. `gone` disconnects when it is dropped.
struct Gated {
    release: Option<Receiver<()>>,
    stuck: Sender<()>,
    lines: Sender<Value>,
    _gone: Sender<()>,
}

impl Write for Gated {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Some(release) = self.release.take() {
            let _ = self.stuck.send(());
            let _ = release.recv();
        }
        let _ = self
            .lines
            .send(serde_json::from_slice(bytes).expect("json"));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Gate {
    release: Sender<()>,
    stuck: Receiver<()>,
    lines: Receiver<Value>,
    gone: Receiver<()>,
}

impl Gate {
    fn line(&self) -> Value {
        self.lines.recv_timeout(WAIT).expect("a line")
    }

    fn wait_stuck(&self) {
        self.stuck.recv_timeout(WAIT).expect("a write");
    }

    fn assert_writer_gone(&self) {
        assert_eq!(
            self.gone.recv_timeout(WAIT),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}

fn gated() -> (Gated, Gate) {
    let (release, released) = mpsc::channel();
    let (stuck_tx, stuck) = mpsc::channel();
    let (lines_tx, lines) = mpsc::channel();
    let (gone_tx, gone) = mpsc::channel();
    let writer = Gated {
        release: Some(released),
        stuck: stuck_tx,
        lines: lines_tx,
        _gone: gone_tx,
    };
    let gate = Gate {
        release,
        stuck,
        lines,
        gone,
    };
    (writer, gate)
}

/// The client's reader; `gone` disconnects when the pump drops it.
struct Watched(PipeReader, #[allow(dead_code)] Sender<()>);

impl Read for Watched {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

fn send(agent: &mut PipeWriter, msg: &Value) {
    let mut line = serde_json::to_vec(msg).unwrap();
    line.push(b'\n');
    agent.write_all(&line).expect("write");
}

fn update(tag: &str) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": "s1", "update": {"sessionUpdate": tag}}})
}

fn permission(id: u64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": "s1", "toolCall": {"toolCallId": "tc"}, "options": []}})
}

fn start(write_wait: Duration) -> (Connection, Receiver<Event>, Gate, PipeWriter) {
    let (reader, agent) = pipe().expect("pipe");
    let (writer, gate) = gated();
    let (handler, events) = Recorder::channel();
    let conn = Connection::start_with(reader, writer, handler, 1 << 20, write_wait);
    (conn, events, gate, agent)
}

fn event(events: &Receiver<Event>) -> Event {
    events.recv_timeout(WAIT).expect("an event")
}

#[test]
fn a_stuck_write_holds_no_caller_and_keeps_the_order() {
    let (conn, _events, gate, _agent) = start(SHORT);
    let id = conn.send_prompt("s1", "one", Vec::new()).expect("queued");
    gate.wait_stuck();
    assert_eq!(
        conn.request("never/sent", json!({}), SHORT),
        Err(AcpError::Timeout)
    );
    conn.cancel("s1").expect("queued");
    let second = conn.send_prompt("s1", "two", Vec::new()).expect("queued");

    gate.release.send(()).expect("release");
    assert_eq!(gate.line()["id"], id);
    // The request that timed out in the queue is not sent late.
    assert_eq!(gate.line()["method"], "session/cancel");
    assert_eq!(gate.line()["id"], second);
}

#[test]
fn the_reader_goes_on_while_a_write_is_stuck() {
    let (reader, mut agent) = pipe().expect("pipe");
    let (writer, gate) = gated();
    let (handler, events) = Recorder::channel();
    let conn = Connection::start_with(reader, writer, handler, 1 << 20, LONG);
    conn.send_prompt("s1", "one", Vec::new()).expect("queued");
    gate.wait_stuck();
    // Each of these makes the reader thread reply.
    send(
        &mut agent,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "fs/read", "params": {}}),
    );
    send(
        &mut agent,
        &json!({"jsonrpc": "2.0", "id": 8, "method": "elicitation/create", "params": 1}),
    );
    send(&mut agent, &update("plan"));
    assert!(matches!(event(&events), Event::Update { tag, .. } if tag == "plan"));
    gate.release.send(()).expect("release");
    assert_eq!(gate.line()["method"], "session/prompt");
    assert_eq!(gate.line()["id"], 7);
    assert_eq!(gate.line()["id"], 8);
}

/// Answers each permission request from the callback, on the reader thread.
struct Answers {
    conn: Receiver<Connection>,
    answered: Sender<Result<(), AcpError>>,
}

impl AcpHandler for Answers {
    fn session_update(&mut self, _: &str, _: &str, _: &Value) {}
    fn permission_requested(&mut self, id: Value, _: PermissionRequest) -> bool {
        let conn = self.conn.recv_timeout(WAIT).expect("the connection");
        let _ = self
            .answered
            .send(conn.answer_permission(&id, &PermissionOutcome::Cancelled));
        true
    }
    fn permission_cancelled(&mut self, _: &Value) {}
    fn elicitation_requested(&mut self, _: &ElicitationRequest) -> bool {
        false
    }
    fn elicitation_cancelled(&mut self, _: &Value) {}
    fn prompt_finished(&mut self, _: u64, _: Result<String, AcpError>) {}
    fn closed(&mut self, _: CloseReason) {}
}

#[test]
fn an_answer_from_the_reader_thread_does_not_wait_for_a_stuck_write() {
    let (reader, mut agent) = pipe().expect("pipe");
    let (writer, gate) = gated();
    let (give, conn_rx) = mpsc::channel();
    let (answered, answer) = mpsc::channel();
    let handler = Box::new(Answers {
        conn: conn_rx,
        answered,
    });
    let conn = Connection::start_with(reader, writer, handler, 1 << 20, LONG);
    conn.send_prompt("s1", "one", Vec::new()).expect("queued");
    gate.wait_stuck();
    give.send(conn.clone()).expect("give");
    send(&mut agent, &permission(3));
    // Within WAIT, far below the write wait.
    assert_eq!(answer.recv_timeout(WAIT).expect("answered"), Ok(()));
    gate.release.send(()).expect("release");
}

#[test]
fn closing_ends_the_threads() {
    let (reader, agent) = pipe().expect("pipe");
    let (pump_alive, pump_gone) = mpsc::channel::<()>();
    let (writer, gate) = gated();
    let (handler, events) = Recorder::channel();
    let conn = Connection::start(Watched(reader, pump_alive), writer, handler);
    drop(agent);
    assert_eq!(event(&events), Event::Closed(CloseReason::Eof));
    // The handler, then the writer and the reader, go; `conn` is still held.
    assert_eq!(
        events.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    gate.assert_writer_gone();
    assert_eq!(
        pump_gone.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(conn.cancel("s1"), Err(AcpError::Closed));
}

#[test]
fn dropping_the_last_handle_drops_the_writer_after_the_queue() {
    let (conn, _events, gate, _agent) = start(SHORT);
    conn.send_prompt("s1", "one", Vec::new()).expect("queued");
    gate.wait_stuck();
    let clone = conn.clone();
    drop(conn);
    clone.cancel("s1").expect("queued");
    drop(clone);
    gate.release.send(()).expect("release");
    assert_eq!(gate.line()["method"], "session/prompt");
    assert_eq!(gate.line()["method"], "session/cancel");
    gate.assert_writer_gone();
}

struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_failed_prompt_write_is_reported_once_and_later_calls_fail() {
    let (reader, mut agent) = pipe().expect("pipe");
    let (handler, events) = Recorder::channel();
    let conn = Connection::start(reader, Broken, handler);
    let id = conn.send_prompt("s1", "one", Vec::new()).expect("queued");
    // Reported although the agent says nothing.
    let Event::Prompt(reported, Err(AcpError::Io(_))) = event(&events) else {
        panic!("expected a failed prompt");
    };
    assert_eq!(reported, id);
    assert!(matches!(
        conn.request("x", json!({}), WAIT),
        Err(AcpError::Io(_))
    ));
    assert!(matches!(conn.cancel("s1"), Err(AcpError::Io(_))));
    // The connection still reads, and the close reports the prompt no more.
    send(&mut agent, &update("plan"));
    assert!(matches!(event(&events), Event::Update { .. }));
    drop(agent);
    assert_eq!(event(&events), Event::Closed(CloseReason::Eof));
    assert!(conn.is_closed());
}
