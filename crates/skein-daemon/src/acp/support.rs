//! Test support: a recording handler and a fake agent on in-memory pipes.

use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write, pipe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::Value;

use super::{AcpError, AcpHandler, CloseReason, Connection, ElicitationRequest, PermissionRequest};

pub(crate) const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    Update {
        session_id: String,
        tag: String,
        update: Value,
    },
    Permission(Value, PermissionRequest),
    PermissionCancelled(Value),
    Elicitation(ElicitationRequest),
    ElicitationCancelled(Value),
    Prompt(u64, Result<String, AcpError>),
    Closed(CloseReason),
}

/// The flag is what `permission_requested` and `elicitation_requested` answer:
/// whether it takes them.
pub(crate) struct Recorder(Sender<Event>, bool);

impl Recorder {
    /// A recorder for a test that brings its own pipes.
    pub fn channel() -> (Box<Recorder>, Receiver<Event>) {
        let (tx, events) = mpsc::channel();
        (Box::new(Recorder(tx, true)), events)
    }
}

impl AcpHandler for Recorder {
    fn session_update(&mut self, session_id: &str, tag: &str, update: &Value) {
        let _ = self.0.send(Event::Update {
            session_id: session_id.into(),
            tag: tag.into(),
            update: update.clone(),
        });
    }
    fn permission_requested(&mut self, request_id: Value, req: PermissionRequest) -> bool {
        let _ = self.0.send(Event::Permission(request_id, req));
        self.1
    }
    fn permission_cancelled(&mut self, request_id: &Value) {
        let _ = self.0.send(Event::PermissionCancelled(request_id.clone()));
    }
    fn elicitation_requested(&mut self, req: &ElicitationRequest) -> bool {
        let _ = self.0.send(Event::Elicitation(req.clone()));
        self.1
    }
    fn elicitation_cancelled(&mut self, request_id: &Value) {
        let _ = self.0.send(Event::ElicitationCancelled(request_id.clone()));
    }
    fn prompt_finished(&mut self, id: u64, result: Result<String, AcpError>) {
        let _ = self.0.send(Event::Prompt(id, result));
    }
    fn closed(&mut self, reason: CloseReason) {
        let _ = self.0.send(Event::Closed(reason));
    }
}

/// The agent's end of a pair of in-memory pipes.
pub(crate) struct Agent {
    from_client: BufReader<PipeReader>,
    /// `None` once dropped to simulate the agent exiting.
    to_client: Option<PipeWriter>,
}

impl Agent {
    /// `(client's reader, client's writer, the agent's end)`.
    pub fn pipes() -> (PipeReader, PipeWriter, Agent) {
        let (client_in, agent_out) = pipe().expect("pipe");
        let (agent_in, client_out) = pipe().expect("pipe");
        let agent = Agent {
            from_client: BufReader::new(agent_in),
            to_client: Some(agent_out),
        };
        (client_in, client_out, agent)
    }

    /// The next message the client wrote; `None` at end of input.
    pub fn try_read(&mut self) -> Option<Value> {
        let mut line = String::new();
        if self.from_client.read_line(&mut line).expect("read") == 0 {
            return None;
        }
        assert!(
            line.ends_with('\n'),
            "message must be one \\n-terminated line"
        );
        Some(serde_json::from_str(&line).expect("client wrote json"))
    }

    /// The next message the client wrote.
    pub fn read(&mut self) -> Value {
        self.try_read().expect("client closed its pipe")
    }

    pub fn send(&mut self, msg: &Value) {
        let mut line = serde_json::to_vec(msg).unwrap();
        line.push(b'\n');
        self.send_raw(&line);
    }

    pub fn send_raw(&mut self, bytes: &[u8]) {
        let w = self.to_client.as_mut().expect("agent already gone");
        w.write_all(bytes).expect("write");
        w.flush().expect("flush");
    }

    pub fn hang_up(&mut self) {
        self.to_client = None;
    }
}

pub(crate) struct Fake {
    pub conn: Connection,
    pub events: Receiver<Event>,
    agent: Agent,
}

impl Fake {
    pub fn new() -> Fake {
        Self::with_limit(None)
    }

    /// A handler that can take no permission request and no elicitation.
    pub fn refusing_requests() -> Fake {
        Self::build(None, false)
    }

    pub fn with_limit(max_line: Option<usize>) -> Fake {
        Self::build(max_line, true)
    }

    fn build(max_line: Option<usize>, takes_requests: bool) -> Fake {
        let (client_in, client_out, agent) = Agent::pipes();
        let (tx, events) = mpsc::channel();
        let handler = Box::new(Recorder(tx, takes_requests));
        let conn = match max_line {
            Some(max) => Connection::start_with_limit(client_in, client_out, handler, max),
            None => Connection::start(client_in, client_out, handler),
        };
        Fake {
            conn,
            events,
            agent,
        }
    }

    /// The next message the client wrote.
    pub fn read(&mut self) -> Value {
        self.agent.read()
    }

    pub fn send(&mut self, msg: &Value) {
        self.agent.send(msg);
    }

    pub fn send_raw(&mut self, bytes: &[u8]) {
        self.agent.send_raw(bytes);
    }

    pub fn hang_up(&mut self) {
        self.agent.hang_up();
    }

    pub fn event(&self) -> Event {
        self.events.recv_timeout(WAIT).expect("an event")
    }
}
