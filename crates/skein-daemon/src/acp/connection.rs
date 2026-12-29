//! The connection: the calls, and the table of requests waiting for a reply.
//! `reader.rs` routes what arrives; `writer.rs` owns the agent's stdin, so no
//! call ever blocks on the pipe: an agent that stops reading holds only its
//! own writer thread.
//!
//! Locking: the state lock is never held while a handler callback runs or
//! while a message is queued, so a handler may call back into the
//! [`Connection`] from inside any callback (answer a permission, send a
//! prompt, cancel). The one thing it must not do is the blocking
//! [`Connection::request`]: callbacks run on the reader thread, which is the
//! thread that would deliver the reply.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::Duration;

use serde_json::{Value, json};
use skein_proto::request::PromptImage;

use super::reader::{Input, run_pump, run_reader};
use super::wire::{
    ElicitationOutcome, ElicitationRequest, PermissionOutcome, PermissionRequest, notification_msg,
    request_msg, result_msg,
};
use super::writer::{Kind, Queue, run_writer};

/// A longer line is a protocol error and closes the connection.
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// How long a call without its own timeout waits to hear that its line was
/// written. After that the line stays queued and the call reports success.
const WRITE_WAIT: Duration = Duration::from_secs(2);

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

pub(super) enum Pending {
    Blocking(Sender<Reply>, Option<OnReply>),
    Prompt,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) closed: bool,
    pub(super) pending: HashMap<u64, Pending>,
    /// Agent request ids (serialized) of permission requests not yet answered.
    pub(super) permissions: HashSet<String>,
    /// The same for elicitations.
    pub(super) elicitations: HashSet<String>,
}

pub(super) struct Shared {
    pub(super) state: Mutex<State>,
    /// The reader thread, which never waits for a write.
    pub(super) reader: OnceLock<ThreadId>,
    next_id: AtomicU64,
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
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

/// Whether a prompt has a text block: always without images, and with images
/// only when the text is not blank.
pub(crate) fn has_text_block(text: &str, images: &[PromptImage]) -> bool {
    images.is_empty() || !text.trim().is_empty()
}

/// A cheap handle (clones share the connection). The reader thread owns the
/// handler, so a handler holding a clone is fine: both go away at close.
///
/// Every message goes out in the order of the calls that sent it. The writer
/// is dropped (the agent's stdin closed) once the connection closes or the
/// last handle is dropped, after what was queued before.
#[derive(Clone)]
pub struct Connection {
    shared: Arc<Shared>,
    /// Only the handles hold this: the threads have weak references.
    queue: Arc<Queue>,
    write_wait: Duration,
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
        Self::start_with(reader, writer, handler, max_line, WRITE_WAIT)
    }

    pub(super) fn start_with<R, W>(
        reader: R,
        writer: W,
        handler: Box<dyn AcpHandler>,
        max_line: usize,
        write_wait: Duration,
    ) -> Connection
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            reader: OnceLock::new(),
            next_id: AtomicU64::new(1),
        });
        let (queue, jobs) = Queue::new();
        let queue = Arc::new(queue);
        // One line at a time: the agent is read no faster than it is handled.
        let (input, inputs) = mpsc::sync_channel::<Input>(1);
        let (writer_shared, unsent) = (Arc::clone(&shared), input.clone());
        let (reader_shared, replies) = (Arc::clone(&shared), Arc::downgrade(&queue));
        // In this order: a later thread is not started when one is missing.
        let started = spawn("skein-acp-write", move || {
            run_writer(&writer_shared, writer, &jobs, &unsent);
        }) && spawn("skein-acp-pump", move || {
            run_pump(reader, &input, max_line);
        }) && spawn("skein-acp-read", move || {
            run_reader(&reader_shared, &replies, &inputs, handler);
        });
        if !started {
            // No reader means no replies: fail every call instead of hanging.
            lock(&shared.state).closed = true;
        }
        Connection {
            shared,
            queue,
            write_wait,
        }
    }

    /// Queues `msg` and waits, at most `write_wait`, to hear that it was
    /// written. On the reader thread it does not wait at all.
    fn write(&self, msg: &Value) -> Result<(), AcpError> {
        let (tx, rx) = mpsc::channel();
        self.queue.push(msg, Kind::Plain(Some(tx)))?;
        if self.shared.reader.get() == Some(&std::thread::current().id()) {
            return Ok(());
        }
        match rx.recv_timeout(self.write_wait) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!("acp: the agent is not reading, a message stays queued");
                Ok(())
            }
            Err(RecvTimeoutError::Disconnected) => Err(AcpError::Closed),
        }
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
    /// stays in the channel. `timeout` covers the time the request waits to be
    /// written, and a failed write arrives on the channel too. A request that
    /// timed out before its turn to be written is never sent.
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
        if let Err(e) = self
            .queue
            .push(&request_msg(id, method, params), Kind::Request(id))
        {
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

    /// Queues a `session/prompt` and returns its request id at once, without
    /// waiting for the write; the result arrives through
    /// [`AcpHandler::prompt_finished`]. An error means nothing will be
    /// reported there. `Ok` means exactly one report, which is
    /// `Err(AcpError::Io)` when the write failed.
    pub fn send_prompt(
        &self,
        session_id: &str,
        text: &str,
        images: Vec<PromptImage>,
    ) -> Result<u64, AcpError> {
        let id = self.shared.register(Pending::Prompt)?;
        let mut blocks = Vec::with_capacity(images.len() + 1);
        if has_text_block(text, &images) {
            blocks.push(json!({"type": "text", "text": text}));
        }
        // The data is moved, not copied: it can be megabytes.
        blocks.extend(images.into_iter().map(|i| {
            let mut block = json!({"type": "image", "mimeType": i.mime_type});
            block["data"] = Value::String(i.data);
            block
        }));
        let mut params = json!({"sessionId": session_id});
        params["prompt"] = Value::Array(blocks);
        if let Err(e) = self
            .queue
            .push(&request_msg(id, "session/prompt", params), Kind::Prompt(id))
            && self.shared.unregister(id)
        {
            return Err(e);
        }
        Ok(id)
    }

    /// # Errors
    /// Closed, or the write failed. `Ok` when written, or when the agent is
    /// not reading: after a short wait the message stays queued, to go out in
    /// its turn.
    pub fn notify(&self, method: &str, params: Value) -> Result<(), AcpError> {
        if lock(&self.shared.state).closed {
            return Err(AcpError::Closed);
        }
        self.write(&notification_msg(method, params))
    }

    /// `session/cancel`, a notification: the pending prompt resolves with
    /// stop reason `cancelled` when the agent gets to it.
    pub fn cancel(&self, session_id: &str) -> Result<(), AcpError> {
        self.notify("session/cancel", json!({"sessionId": session_id}))
    }

    /// Replies to a `session/request_permission`. Errors when that request is
    /// not pending: already answered, cancelled by the agent, or unknown.
    /// `Ok` when written, or still queued behind a write the agent is not
    /// reading (as for [`notify`](Self::notify)).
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
        self.write(&result_msg(request_id, outcome.to_result()))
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
        self.write(&result_msg(request_id, outcome.to_result()))
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.shared.state).closed
    }
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> bool {
    let spawned = std::thread::Builder::new().name(name.into()).spawn(run);
    if let Err(e) = &spawned {
        tracing::error!("acp: {name} did not start: {e}");
    }
    spawned.is_ok()
}
