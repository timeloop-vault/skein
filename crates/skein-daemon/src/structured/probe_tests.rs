//! The liveness probe (#1150) of the real session: replies go in over a pipe,
//! and what the client writes arrives on a channel, so that "nothing was sent"
//! is a receive that times out.

use std::io::{PipeWriter, Write, pipe};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::events::{Core, EndReason};
use super::probe::ProbeSpec;
use super::process;
use super::session::{Open, StructuredSession};
use super::session_tests::{Ev, next, recorder};
use crate::acp::AcpError;
use crate::acp::support::WAIT;

const INTERVAL: Duration = Duration::from_millis(20);
/// Long enough for several probes to have been sent.
const SEVERAL: Duration = Duration::from_millis(200);
/// Far below the status request's own timeout.
const PROMPTLY: Duration = Duration::from_secs(2);

/// The client's writer: one channel message per line.
struct Lines {
    /// Once set, every write fails.
    broken: Arc<AtomicBool>,
    tx: Sender<Value>,
    buf: Vec<u8>,
}

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.broken.load(Ordering::SeqCst) {
            // `null` on the wire: a write has failed.
            let _ = self.tx.send(Value::Null);
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.buf.extend_from_slice(bytes);
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let _ = self.tx.send(serde_json::from_slice(&line).expect("json"));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Peer {
    broken: Arc<AtomicBool>,
    wire: Receiver<Value>,
    /// `None` once hung up.
    out: Option<PipeWriter>,
    core: Arc<Core>,
}

impl Peer {
    fn read(&self) -> Value {
        self.wire.recv_timeout(WAIT).expect("a request")
    }

    fn send(&mut self, msg: &Value) {
        let mut line = serde_json::to_vec(msg).unwrap();
        line.push(b'\n');
        let out = self.out.as_mut().expect("hung up");
        out.write_all(&line).expect("write");
    }

    fn reply(&mut self, req: &Value, result: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": result}));
    }

    fn fail(&mut self, req: &Value, error: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": req["id"], "error": error}));
    }

    fn probe(&self) -> Value {
        let req = self.read();
        assert_eq!(req["method"], "session/status", "{req}");
        req
    }

    /// The next request that is not a probe; probes before it are `open`.
    fn after_probes(&mut self) -> Value {
        let began = Instant::now();
        loop {
            let req = self.read();
            if req["method"] != "session/status" {
                return req;
            }
            self.reply(&req, &json!({"status": "open"}));
            assert!(began.elapsed() < WAIT, "only probes");
        }
    }

    fn nothing_is_sent(&self) {
        match self.wire.recv_timeout(SEVERAL) {
            Err(RecvTimeoutError::Timeout) => {}
            other => panic!("expected silence, got {other:?}"),
        }
    }
}

/// A live session `s1`, probed every `interval` when given.
fn start(interval: Option<Duration>) -> (Peer, StructuredSession, Receiver<Ev>) {
    let (reader, out) = pipe().expect("pipe");
    let (tx, wire) = mpsc::channel();
    let broken = Arc::new(AtomicBool::new(false));
    let writer = Lines {
        broken: Arc::clone(&broken),
        tx,
        buf: Vec::new(),
    };
    let (core, events): (Arc<Core>, _) = recorder();
    let session_core = Arc::clone(&core);
    let handle = std::thread::spawn(move || {
        let open = Open {
            cwd: Path::new("/work/room"),
            resume: None,
            plugin_dir: None,
            agent: None,
        };
        match interval {
            Some(interval) => {
                let spec = ProbeSpec {
                    interval,
                    harness_id: "h1".to_owned(),
                };
                StructuredSession::start_over_probing(
                    &core,
                    None,
                    reader,
                    writer,
                    &open,
                    Some(spec),
                )
            }
            None => StructuredSession::start_over(&core, None, reader, writer, &open),
        }
    });
    let mut peer = Peer {
        broken,
        wire,
        out: Some(out),
        core: session_core,
    };
    for (method, result) in [
        ("initialize", json!({"protocolVersion": 1})),
        ("session/new", json!({"sessionId": "s1"})),
        ("session/set_mode", json!({})),
    ] {
        let req = peer.read();
        assert_eq!(req["method"], method);
        peer.reply(&req, &result);
    }
    let session = handle.join().unwrap().expect("started");
    (peer, session, events)
}

fn probed() -> (Peer, StructuredSession, Receiver<Ev>) {
    start(Some(INTERVAL))
}

fn no_event(rx: &Receiver<Ev>) {
    let ev = rx.try_recv();
    assert!(ev.is_err(), "no event, got {ev:?}");
}

fn expect_end(rx: &Receiver<Ev>, reason: EndReason) {
    let ev = next(rx);
    assert!(
        matches!(&ev, Ev::Ended(end) if end.reason == reason && end.exit_code.is_none()),
        "{ev:?}"
    );
}

fn resource_not_found() -> Value {
    json!({"code": -32002, "message": "Resource not found", "data": {"sessionId": "s1"}})
}

#[test]
fn the_probe_asks_for_the_session_status_and_open_keeps_it_live() {
    let (mut peer, session, events) = probed();
    for _ in 0..4 {
        let req = peer.probe();
        assert_eq!(req["params"], json!({"sessionId": "s1"}));
        peer.reply(&req, &json!({"status": "open"}));
    }
    // The next probe shows that the last answer was taken.
    peer.probe();
    no_event(&events);
    assert!(session.is_live());
    session.stop();
}

/// One end, no further probe, and `stop` adds nothing.
fn a_probe_answer_ends_the_session(answer: impl FnOnce(&mut Peer, &Value)) {
    let (mut peer, session, events) = probed();
    let req = peer.probe();
    answer(&mut peer, &req);
    expect_end(&events, EndReason::AgentGone);
    peer.nothing_is_sent();
    no_event(&events);
    assert!(!session.is_live());
    session.stop();
    no_event(&events);
}

#[test]
fn a_probe_that_cannot_be_written_ends_the_session_as_disconnected() {
    let (mut peer, session, events) = probed();
    // With one probe waiting for its answer, the next write is the first to fail.
    let req = peer.probe();
    peer.broken.store(true, Ordering::SeqCst);
    peer.reply(&req, &json!({"status": "open"}));
    // The adapter's stdout stays open: only the failed write says anything.
    expect_end(&events, EndReason::Disconnected);
    assert!(!session.is_live());
    session.stop();
    no_event(&events);
}

#[test]
fn a_session_that_ends_just_after_a_failed_write_keeps_its_own_reason() {
    let (mut peer, session, events) = probed();
    let req = peer.probe();
    peer.broken.store(true, Ordering::SeqCst);
    peer.reply(&req, &json!({"status": "open"}));
    assert_eq!(peer.read(), Value::Null);
    // The probe has the failure by now, and the reap is still to come.
    let early = events.recv_timeout(process::POLL * 2);
    assert!(early.is_err(), "{early:?}");
    peer.core.end(Some(1), EndReason::Exited);
    let ev = next(&events);
    assert!(
        matches!(&ev, Ev::Ended(end) if end.reason == EndReason::Exited && end.exit_code == Some(1)),
        "{ev:?}"
    );
    session.stop();
    no_event(&events);
}

#[test]
fn a_saved_status_ends_the_session_once_as_agent_gone() {
    a_probe_answer_ends_the_session(|peer, req| peer.reply(req, &json!({"status": "saved"})));
}

#[test]
fn a_resource_not_found_probe_error_ends_the_session_once() {
    a_probe_answer_ends_the_session(|peer, req| peer.fail(req, &resource_not_found()));
}

#[test]
fn an_unrelated_error_or_a_reply_without_status_keeps_the_probe_going() {
    let (mut peer, session, events) = probed();
    let req = peer.probe();
    peer.fail(
        &req,
        &json!({"code": -32000, "message": "Authentication required"}),
    );
    let req = peer.probe();
    peer.reply(&req, &json!({}));
    let req = peer.probe();
    peer.reply(&req, &json!({"status": null}));
    peer.probe();
    no_event(&events);
    assert!(session.is_live());
    session.stop();
}

#[test]
fn method_not_found_stops_the_probing_and_keeps_the_session() {
    let (mut peer, session, events) = probed();
    let req = peer.probe();
    peer.fail(
        &req,
        &json!({"code": -32601, "message": "Method not found"}),
    );
    peer.nothing_is_sent();
    no_event(&events);
    assert!(session.is_live());
    session.stop();
}

#[test]
fn stop_with_a_probe_unanswered_returns_promptly_and_ends_the_probing() {
    let (peer, session, events) = probed();
    peer.probe();
    let began = Instant::now();
    session.stop();
    let took = began.elapsed();
    assert!(took < PROMPTLY, "{took:?}");
    expect_end(&events, EndReason::Stopped);
    // Nothing follows the probe. The wire disconnects only if `stop` could take
    // the writer, which the probe thread may still have held then.
    let after = peer.wire.recv_timeout(SEVERAL);
    assert!(after.is_err(), "{after:?}");
    no_event(&events);
}

#[test]
fn stop_between_probes_does_not_wait_for_the_interval() {
    let (peer, session, events) = start(Some(Duration::from_secs(60)));
    let began = Instant::now();
    session.stop();
    let took = began.elapsed();
    assert!(took < PROMPTLY, "{took:?}");
    expect_end(&events, EndReason::Stopped);
    let after = peer.wire.recv_timeout(WAIT);
    assert_eq!(after, Err(RecvTimeoutError::Disconnected));
}

#[test]
fn a_late_probe_answer_after_a_prompt_ended_the_session_adds_no_end() {
    for late in [Ok(json!({"status": "saved"})), Err(resource_not_found())] {
        let (mut peer, session, events) = probed();
        // Unanswered, so the probe thread sends nothing more meanwhile.
        let probe = peer.probe();
        let id = session.send_prompt("go", Vec::new()).unwrap();
        let prompt = peer.read();
        assert_eq!(prompt["method"], "session/prompt");
        peer.fail(&prompt, &resource_not_found());
        let ev = next(&events);
        assert!(
            matches!(ev, Ev::Prompt(pid, Err(AcpError::Rpc { .. })) if pid == id),
            "{ev:?}"
        );
        expect_end(&events, EndReason::AgentGone);
        match late {
            Ok(result) => peer.reply(&probe, &result),
            Err(error) => peer.fail(&probe, &error),
        }
        peer.nothing_is_sent();
        no_event(&events);
        session.stop();
        no_event(&events);
    }
}

#[test]
fn the_connection_closing_during_a_probe_ends_the_session_once() {
    let (mut peer, session, events) = probed();
    peer.probe();
    peer.out = None;
    expect_end(&events, EndReason::Disconnected);
    peer.nothing_is_sent();
    no_event(&events);
    let began = Instant::now();
    session.stop();
    assert!(began.elapsed() < PROMPTLY);
    no_event(&events);
}

#[test]
fn a_prompt_in_flight_is_probed_and_keeps_its_own_result() {
    let (mut peer, session, events) = probed();
    let id = session.send_prompt("go", Vec::new()).unwrap();
    let prompt = peer.after_probes();
    assert_eq!(prompt["method"], "session/prompt");
    for _ in 0..3 {
        let req = peer.probe();
        peer.reply(&req, &json!({"status": "open"}));
    }
    peer.reply(&prompt, &json!({"stopReason": "end_turn"}));
    let ev = next(&events);
    assert!(
        matches!(&ev, Ev::Prompt(pid, Ok(stop)) if *pid == id && stop == "end_turn"),
        "{ev:?}"
    );
    peer.probe();
    no_event(&events);
    assert!(session.is_live());
    session.stop();
}

#[test]
fn a_session_started_without_a_probe_never_asks_for_its_status() {
    let (peer, session, events) = start(None);
    peer.nothing_is_sent();
    no_event(&events);
    assert!(session.is_live());
    session.stop();
}
