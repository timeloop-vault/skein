//! What a [`super::session::StructuredSession`] reports, and the machinery
//! that turns the ACP connection's callbacks and the process exit into it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::acp::{AcpError, AcpHandler, CloseReason, ElicitationRequest, PermissionRequest, Reply};

use super::agent_gone::is_agent_gone;

/// A permission dialog the agent is waiting on, answered with
/// `StructuredSession::answer_permission(request_id, ..)`.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingPermission {
    /// The agent's JSON-RPC request id, echoed back in the answer.
    pub request_id: Value,
    pub tool_call_id: String,
    pub title: Option<String>,
    /// `toolCall._meta.claudeCode.toolName`.
    pub tool_name: Option<String>,
    /// Set when a subagent asks: the id of the parent `Agent` tool use.
    pub parent_tool_use_id: Option<String>,
    /// `(option_id, name, kind)` in the order the agent listed them.
    pub options: Vec<(String, String, String)>,
}

/// Why the session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The adapter process exited by itself.
    Exited,
    /// The connection closed first (EOF, read error, oversize line).
    Disconnected,
    /// `StructuredSession::stop` was called.
    Stopped,
    /// An error or the liveness probe said Claude Code is gone, while the
    /// adapter lives on (#1150).
    AgentGone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionEnd {
    /// `None` when unknown: killed by a signal, or the connection closed
    /// before the process was seen to exit, or stopped.
    pub exit_code: Option<i32>,
    pub reason: EndReason,
}

/// Receives a session's events. Called from the ACP reader thread
/// (`skein-acp-read`), the process waiter thread (`skein-acp-wait`) or the
/// thread that calls `stop`/`start`. The ACP callbacks (permission, prompt,
/// update) share the reader thread, in arrival order; `ended` may run on
/// any of the others, concurrently with them. Implementations MUST NOT block:
/// a blocked reader thread stalls every reply, a blocked waiter delays the
/// exit notice. They may call the non-blocking session methods, including
/// `stop` (which waits up to two seconds for the adapter, so hand it to
/// another thread if that matters).
pub trait SessionEvents: Send + Sync {
    /// `true` when the request was taken and will be answered later, `false`
    /// when nothing can take it: the connection then answers it cancelled.
    fn permission_requested(&self, permission: PendingPermission) -> bool;
    /// The agent withdrew a request (`$/cancel_request`).
    fn permission_cancelled(&self, request_id: &Value);
    /// A form the agent asks the user to fill in. `true` when it was taken and
    /// will be answered later, `false` to have it answered `cancel`.
    fn elicitation_requested(&self, request: &ElicitationRequest) -> bool;
    /// The agent withdrew a form (`$/cancel_request`).
    fn elicitation_cancelled(&self, request_id: &Value);
    /// A prompt from `send_prompt` finished: the stop reason, or why not.
    fn prompt_finished(&self, prompt_id: u64, result: Result<String, AcpError>);
    /// A raw `session/update`: its tag and the whole update object.
    fn update(&self, tag: &str, update: &Value);
    /// `session/load` answered: the updates so far are the replayed history of
    /// the conversation, later ones are live. On the reader thread, in order
    /// with [`update`](Self::update).
    fn history_replayed(&self);
    /// Exactly once per started session, whichever of the process exit, the
    /// connection close and `stop` happens first. Not called when `start`
    /// failed.
    fn ended(&self, end: SessionEnd);
}

enum Gate {
    /// `start` has not returned: an end is held back, and dropped when the
    /// start fails.
    Starting(Option<SessionEnd>),
    Live,
    Done,
}

/// The dedupe point for `ended`, shared by the handler, the process waiter
/// and the session.
pub(super) struct Core {
    events: Arc<dyn SessionEvents>,
    gate: Mutex<Gate>,
    stopping: AtomicBool,
    /// Wakes the liveness probe (`probe.rs`) to exit.
    probe: Mutex<Option<Sender<Reply>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    pub(super) fn new(events: Arc<dyn SessionEvents>) -> Arc<Self> {
        Arc::new(Self {
            events,
            gate: Mutex::new(Gate::Starting(None)),
            stopping: AtomicBool::new(false),
            probe: Mutex::new(None),
        })
    }

    /// Mark that `stop` began: any end from here on is reported as stopped.
    pub(super) fn begin_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.wake_probe();
    }

    /// Have `probe` told when the session stops or ends; false when it
    /// already has.
    pub(super) fn watch(&self, probe: Sender<Reply>) -> bool {
        // Under the gate lock: an end either is seen here or wakes `probe`.
        let gate = lock(&self.gate);
        let live = matches!(*gate, Gate::Live) && !self.stopping.load(Ordering::SeqCst);
        if live {
            *lock(&self.probe) = Some(probe);
        }
        live
    }

    pub(super) fn wake_probe(&self) {
        if let Some(probe) = lock(&self.probe).take() {
            let _ = probe.send(Err(AcpError::Closed));
        }
    }

    /// The session is stopping or has ended.
    pub(super) fn is_over(&self) -> bool {
        self.stopping.load(Ordering::SeqCst) || self.is_done()
    }

    pub(super) fn history_replayed(&self) {
        self.events.history_replayed();
    }

    pub(super) fn end(&self, exit_code: Option<i32>, reason: EndReason) {
        let reason = if self.stopping.load(Ordering::SeqCst) {
            EndReason::Stopped
        } else {
            reason
        };
        let end = SessionEnd { exit_code, reason };
        let mut gate = lock(&self.gate);
        match &mut *gate {
            Gate::Starting(held) => {
                // The process exit carries the code: let it win over a close.
                if held.is_none_or(|h| h.exit_code.is_none() && exit_code.is_some()) {
                    *held = Some(end);
                }
            }
            Gate::Live => {
                *gate = Gate::Done;
                drop(gate);
                self.wake_probe();
                self.events.ended(end);
            }
            Gate::Done => {}
        }
    }

    /// End the session when `error` says the agent behind it is gone; returns
    /// whether it says so. Like any end, at most once, and not under a lock
    /// an `ended` takes.
    pub(super) fn end_if_agent_gone(&self, error: &AcpError) -> bool {
        let gone = is_agent_gone(error);
        if gone {
            self.end(None, EndReason::AgentGone);
        }
        gone
    }

    /// `start` succeeded: deliver an end that happened meanwhile, on the
    /// calling thread.
    pub(super) fn arm(&self) {
        let mut gate = lock(&self.gate);
        let held = match &mut *gate {
            Gate::Starting(held) => held.take(),
            _ => return,
        };
        if let Some(end) = held {
            *gate = Gate::Done;
            drop(gate);
            self.events.ended(end);
        } else {
            *gate = Gate::Live;
        }
    }

    /// `start` failed: nothing is ever reported.
    pub(super) fn abandon(&self) {
        *lock(&self.gate) = Gate::Done;
    }

    pub(super) fn is_done(&self) -> bool {
        matches!(*lock(&self.gate), Gate::Done)
    }
}

/// The [`AcpHandler`] of a session: forwards to the events.
pub(super) struct Handler(pub(super) Arc<Core>);

impl AcpHandler for Handler {
    fn session_update(&mut self, _session_id: &str, tag: &str, update: &Value) {
        self.0.events.update(tag, update);
    }

    fn permission_requested(&mut self, request_id: Value, req: PermissionRequest) -> bool {
        let permission = PendingPermission {
            request_id,
            tool_call_id: req.tool_call.tool_call_id.clone(),
            title: req.tool_call.title.clone(),
            tool_name: req.tool_name().map(str::to_owned),
            parent_tool_use_id: req.parent_tool_use_id().map(str::to_owned),
            options: req
                .options
                .iter()
                .map(|o| (o.option_id.clone(), o.name.clone(), o.kind.clone()))
                .collect(),
        };
        self.0.events.permission_requested(permission)
    }

    fn permission_cancelled(&mut self, request_id: &Value) {
        self.0.events.permission_cancelled(request_id);
    }

    fn elicitation_requested(&mut self, req: &ElicitationRequest) -> bool {
        self.0.events.elicitation_requested(req)
    }

    fn elicitation_cancelled(&mut self, request_id: &Value) {
        self.0.events.elicitation_cancelled(request_id);
    }

    fn prompt_finished(&mut self, id: u64, result: Result<String, AcpError>) {
        let error = result.as_ref().err().cloned();
        // The prompt's end is reported first, then the session's.
        self.0.events.prompt_finished(id, result);
        if let Some(error) = error {
            self.0.end_if_agent_gone(&error);
        }
    }

    fn closed(&mut self, _reason: CloseReason) {
        self.0.end(None, EndReason::Disconnected);
    }
}
