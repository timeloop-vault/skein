//! The connection: one reader thread, a mutex-guarded writer and the table of
//! requests waiting for a reply.
//!
//! Locking: the state lock is never held while a handler callback runs or
//! while a message is written, so a handler may call back into the
//! [`Connection`] from inside any callback (answer a permission, send a
//! prompt, cancel). The one thing it must not do is the blocking
//! [`Connection::request`]: callbacks run on the reader thread, which is the
//! thread that would deliver the reply.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use super::wire::{
    ElicitationOutcome, ElicitationRequest, INVALID_PARAMS, Incoming, METHOD_NOT_FOUND,
    PermissionOutcome, PermissionRequest, error_msg, notification_msg, parse_incoming, request_msg,
    result_msg,
};

/// A longer line is a protocol error and closes the connection.
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcpError {
    /// The connection is closed (or closed while the call was waiting).
    Closed,
    Timeout,
    /// The agent answered with a JSON-RPC error.
    Rpc {
        code: i64,
        message: String,
    },
    Protocol(String),
    Io(String),
    /// An answer to an agent request that is not pending: already
    /// answered, withdrawn by the agent (`$/cancel_request`) or unknown.
    NotPending,
}

impl fmt::Display for AcpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => write!(f, "connection closed"),
            Self::Timeout => write!(f, "request timed out"),
            Self::Rpc { code, message } => write!(f, "agent error {code}: {message}"),
            Self::Protocol(m) => write!(f, "protocol error: {m}"),
            Self::Io(m) => write!(f, "io error: {m}"),
            Self::NotPending => write!(f, "no pending agent request with that id"),
        }
    }
}

impl std::error::Error for AcpError {}

/// Why the reader stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseReason {
    Eof,
    /// A read error or a protocol violation (an oversize line).
    Error(String),
}

/// Receives what the agent sends. Every callback runs on the reader thread,
/// in arrival order.
pub trait AcpHandler: Send {
    fn session_update(&mut self, session_id: &str, tag: &str, update: &Value);
    /// `true`: answer later with [`Connection::answer_permission`], any
    /// thread. `false`: nothing can take the request, and the connection
    /// answers it `cancelled` at once.
    fn permission_requested(&mut self, request_id: Value, req: PermissionRequest) -> bool;
    fn permission_cancelled(&mut self, request_id: &Value);
    /// `true`: answer later with [`Connection::answer_elicitation`], any
    /// thread. `false`: nothing can take the form, and the connection answers
    /// it `cancel` at once.
    fn elicitation_requested(&mut self, req: &ElicitationRequest) -> bool;
    fn elicitation_cancelled(&mut self, request_id: &Value);
    fn prompt_finished(&mut self, id: u64, result: Result<String, AcpError>);
    /// Called exactly once, after every unfinished prompt got its
    /// `prompt_finished(Err(Closed))`.
    fn closed(&mut self, reason: CloseReason);
}

/// Runs on the reader thread when a request's successful reply arrives, before
/// the waiting caller gets it: every notification routed before it has been
/// handled, none that came after the reply has.
type OnReply = Box<dyn FnOnce() + Send>;

/// What a waiting caller gets.
pub type Reply = Result<Value, AcpError>;

enum Pending {
    Blocking(Sender<Reply>, Option<OnReply>),
    Prompt,
}

#[derive(Default)]
struct State {
    closed: bool,
    pending: HashMap<u64, Pending>,
    /// Agent request ids (serialized) of permission requests not yet answered.
    permissions: HashSet<String>,
    /// The same for elicitations.
    elicitations: HashSet<String>,
}

struct Shared {
    writer: Mutex<Box<dyn Write + Send>>,
    state: Mutex<State>,
    next_id: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn write(&self, msg: &Value) -> Result<(), AcpError> {
        let mut line = serde_json::to_vec(msg).map_err(|e| AcpError::Protocol(e.to_string()))?;
        line.push(b'\n');
        let mut w = lock(&self.writer);
        w.write_all(&line)
            .and_then(|()| w.flush())
            .map_err(|e| AcpError::Io(e.to_string()))
    }

    fn register(&self, pending: Pending) -> Result<u64, AcpError> {
        let mut st = lock(&self.state);
        if st.closed {
            return Err(AcpError::Closed);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        st.pending.insert(id, pending);
        Ok(id)
    }

    /// Whether the entry was still there: false once the reader took it,
    /// and so reports it.
    fn unregister(&self, id: u64) -> bool {
        lock(&self.state).pending.remove(&id).is_some()
    }
}

/// A cheap handle (clones share the connection). The reader thread owns the
/// handler, so a handler holding a clone is fine: both go away at close.
#[derive(Clone)]
pub struct Connection {
    shared: Arc<Shared>,
}

impl Connection {
    pub fn start<R, W>(reader: R, writer: W, handler: Box<dyn AcpHandler>) -> Connection
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        Self::start_with_limit(reader, writer, handler, MAX_LINE_BYTES)
    }

    pub(super) fn start_with_limit<R, W>(
        reader: R,
        writer: W,
        handler: Box<dyn AcpHandler>,
        max_line: usize,
    ) -> Connection
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let shared = Arc::new(Shared {
            writer: Mutex::new(Box::new(writer)),
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
        });
        let thread_shared = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("skein-acp-read".into())
            .spawn(move || run_reader(&thread_shared, reader, handler, max_line));
        if let Err(e) = spawned {
            // No reader means no replies: fail every call instead of hanging.
            tracing::error!("acp: reader thread did not start: {e}");
            lock(&shared.state).closed = true;
        }
        Connection { shared }
    }

    /// Sends a request and waits for its reply. Not for use from a handler
    /// callback (it would wait for the thread it runs on).
    pub fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, AcpError> {
        self.blocking(method, params, timeout, None)
    }

    /// [`request`](Self::request), with `on_reply` run on the reader thread at
    /// the point the successful reply arrives, so it sits in arrival order
    /// between the notifications. It must not block. Not run on an error.
    pub(super) fn request_marking_reply(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        on_reply: impl FnOnce() + Send + 'static,
    ) -> Result<Value, AcpError> {
        self.blocking(method, params, timeout, Some(Box::new(on_reply)))
    }

    fn blocking(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        on_reply: Option<OnReply>,
    ) -> Result<Value, AcpError> {
        let (tx, rx) = mpsc::channel();
        self.request_on(method, params, timeout, tx, &rx, on_reply)
    }

    /// The same over the caller's own channel, so that the caller can end the
    /// wait by sending on it. A reply that loses the race with the timeout
    /// stays in the channel.
    pub(super) fn request_on(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        tx: Sender<Reply>,
        rx: &Receiver<Reply>,
        on_reply: Option<OnReply>,
    ) -> Result<Value, AcpError> {
        let id = self.shared.register(Pending::Blocking(tx, on_reply))?;
        if let Err(e) = self.shared.write(&request_msg(id, method, params)) {
            self.shared.unregister(id);
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                self.shared.unregister(id);
                Err(AcpError::Timeout)
            }
            Err(RecvTimeoutError::Disconnected) => Err(AcpError::Closed),
        }
    }

    /// Sends a `session/prompt` and returns its request id at once; the
    /// result arrives through [`AcpHandler::prompt_finished`]. An error means
    /// nothing will be reported there: a failed write whose prompt the reader
    /// already took (the agent exited) is `Ok`, the reader's report standing.
    pub fn send_prompt(&self, session_id: &str, text: &str) -> Result<u64, AcpError> {
        let id = self.shared.register(Pending::Prompt)?;
        let params = json!({
            "sessionId": session_id,
            "prompt": [{"type": "text", "text": text}],
        });
        if let Err(e) = self
            .shared
            .write(&request_msg(id, "session/prompt", params))
            && self.shared.unregister(id)
        {
            return Err(e);
        }
        Ok(id)
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), AcpError> {
        if lock(&self.shared.state).closed {
            return Err(AcpError::Closed);
        }
        self.shared.write(&notification_msg(method, params))
    }

    /// `session/cancel`, a notification: the pending prompt resolves with
    /// stop reason `cancelled` when the agent gets to it.
    pub fn cancel(&self, session_id: &str) -> Result<(), AcpError> {
        self.notify("session/cancel", json!({"sessionId": session_id}))
    }

    /// Replies to a `session/request_permission`. Errors when that request is
    /// not pending: already answered, cancelled by the agent, or unknown.
    pub fn answer_permission(
        &self,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AcpError> {
        {
            let mut st = lock(&self.shared.state);
            if st.closed {
                return Err(AcpError::Closed);
            }
            if !st.permissions.remove(&request_id.to_string()) {
                return Err(AcpError::NotPending);
            }
        }
        self.shared
            .write(&result_msg(request_id, outcome.to_result()))
    }

    /// Replies to an `elicitation/create`, with the errors of
    /// [`answer_permission`](Self::answer_permission).
    pub fn answer_elicitation(
        &self,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AcpError> {
        {
            let mut st = lock(&self.shared.state);
            if st.closed {
                return Err(AcpError::Closed);
            }
            if !st.elicitations.remove(&request_id.to_string()) {
                return Err(AcpError::NotPending);
            }
        }
        self.shared
            .write(&result_msg(request_id, outcome.to_result()))
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.shared.state).closed
    }
}

fn run_reader<R: Read>(
    shared: &Shared,
    reader: R,
    mut handler: Box<dyn AcpHandler>,
    max_line: usize,
) {
    let reason = read_loop(shared, reader, handler.as_mut(), max_line);
    let mut unfinished = Vec::new();
    {
        let mut st = lock(&shared.state);
        st.closed = true;
        st.permissions.clear();
        st.elicitations.clear();
        for (id, pending) in st.pending.drain() {
            match pending {
                Pending::Blocking(tx, _) => {
                    let _ = tx.send(Err(AcpError::Closed));
                }
                Pending::Prompt => unfinished.push(id),
            }
        }
    }
    unfinished.sort_unstable();
    for id in unfinished {
        handler.prompt_finished(id, Err(AcpError::Closed));
    }
    tracing::debug!("acp: connection closed: {reason:?}");
    handler.closed(reason);
}

fn read_loop<R: Read>(
    shared: &Shared,
    reader: R,
    handler: &mut dyn AcpHandler,
    max_line: usize,
) -> CloseReason {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let limit = u64::try_from(max_line)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        match (&mut reader).take(limit).read_until(b'\n', &mut buf) {
            Ok(0) => return CloseReason::Eof,
            Ok(_) => {}
            Err(e) => return CloseReason::Error(format!("read failed: {e}")),
        }
        let complete = buf.last() == Some(&b'\n');
        if complete {
            buf.pop();
        }
        if buf.len() > max_line {
            return CloseReason::Error(format!("line longer than {max_line} bytes"));
        }
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(msg) = parse_incoming(&buf) {
            route(shared, handler, msg);
        } else {
            tracing::debug!("acp: skipped a malformed line of {} bytes", buf.len());
        }
    }
}

fn route(shared: &Shared, handler: &mut dyn AcpHandler, msg: Incoming) {
    match msg {
        Incoming::Response { id, outcome } => route_response(shared, handler, &id, outcome),
        Incoming::Request { id, method, params } => {
            route_request(shared, handler, id, &method, params);
        }
        Incoming::Notification { method, params } => {
            route_notification(shared, handler, &method, &params);
        }
    }
}

fn route_response(
    shared: &Shared,
    handler: &mut dyn AcpHandler,
    id: &Value,
    outcome: Result<Value, (i64, String)>,
) {
    let pending = id
        .as_u64()
        .and_then(|id| lock(&shared.state).pending.remove(&id));
    let result = outcome.map_err(|(code, message)| AcpError::Rpc { code, message });
    match (pending, id.as_u64()) {
        (Some(Pending::Blocking(tx, on_reply)), _) => {
            if result.is_ok()
                && let Some(on_reply) = on_reply
            {
                on_reply();
            }
            let _ = tx.send(result);
        }
        (Some(Pending::Prompt), Some(id)) => {
            let stop = result.and_then(|v| {
                v.get("stopReason")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| AcpError::Protocol("prompt reply has no stopReason".into()))
            });
            handler.prompt_finished(id, stop);
        }
        _ => tracing::debug!("acp: ignored a response for an unknown request id"),
    }
}

fn route_request(
    shared: &Shared,
    handler: &mut dyn AcpHandler,
    id: Value,
    method: &str,
    params: Value,
) {
    if method == "session/request_permission" {
        match serde_json::from_value::<PermissionRequest>(params) {
            Ok(req) => {
                let reply_id = id.clone();
                let key = id.to_string();
                lock(&shared.state).permissions.insert(key.clone());
                if !handler.permission_requested(id, req) {
                    // Removed first, so an answer already sent is not doubled.
                    let unanswered = lock(&shared.state).permissions.remove(&key);
                    if unanswered {
                        tracing::info!(
                            "acp: answered a permission request cancelled, no session could take it"
                        );
                        let outcome = PermissionOutcome::Cancelled.to_result();
                        reply(shared, &result_msg(&reply_id, outcome));
                    }
                }
            }
            Err(_) => reply(shared, &error_msg(&id, INVALID_PARAMS, "invalid params")),
        }
        return;
    }
    if method == "elicitation/create" {
        route_elicitation(shared, handler, id, params);
        return;
    }
    tracing::debug!("acp: refused agent request {method}");
    reply(
        shared,
        &error_msg(&id, METHOD_NOT_FOUND, "method not found"),
    );
}

fn route_elicitation(shared: &Shared, handler: &mut dyn AcpHandler, id: Value, params: Value) {
    let Ok(mut req) = serde_json::from_value::<ElicitationRequest>(params) else {
        reply(shared, &error_msg(&id, INVALID_PARAMS, "invalid params"));
        return;
    };
    // The message, schema and answer are agent or user text: never logged.
    tracing::debug!(
        "acp: elicitation/create {id}, tool call id present: {}",
        req.tool_call_id.is_some()
    );
    let key = id.to_string();
    req.id = id;
    lock(&shared.state).elicitations.insert(key.clone());
    if !handler.elicitation_requested(&req) {
        // Removed first, so an answer already sent is not doubled.
        let unanswered = lock(&shared.state).elicitations.remove(&key);
        if unanswered {
            tracing::info!("acp: answered an elicitation cancel, no session could take it");
            let outcome = ElicitationOutcome::Cancel.to_result();
            reply(shared, &result_msg(&req.id, outcome));
        }
    }
}

fn route_notification(shared: &Shared, handler: &mut dyn AcpHandler, method: &str, params: &Value) {
    match method {
        "session/update" => {
            let session_id = params.get("sessionId").and_then(Value::as_str);
            let update = params.get("update");
            let tag = update
                .and_then(|u| u.get("sessionUpdate"))
                .and_then(Value::as_str);
            if let (Some(session_id), Some(update), Some(tag)) = (session_id, update, tag) {
                handler.session_update(session_id, tag, update);
            } else {
                tracing::debug!("acp: skipped a session/update without session or tag");
            }
        }
        "$/cancel_request" => {
            let id = params.get("id").or_else(|| params.get("requestId"));
            if let Some(id) = id {
                let key = id.to_string();
                // Each lock ends with its statement: none is held in a callback.
                let elicitation = lock(&shared.state).elicitations.remove(&key);
                if elicitation {
                    tracing::debug!("acp: the agent withdrew elicitation {id}");
                    handler.elicitation_cancelled(id);
                    return;
                }
                let permission = lock(&shared.state).permissions.remove(&key);
                if permission {
                    handler.permission_cancelled(id);
                }
            }
        }
        _ => tracing::debug!("acp: ignored notification {method}"),
    }
}

fn reply(shared: &Shared, msg: &Value) {
    if let Err(e) = shared.write(msg) {
        tracing::debug!("acp: could not answer an agent request: {e}");
    }
}
