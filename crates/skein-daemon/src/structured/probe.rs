//! The liveness probe (#1150): the adapter stays alive when its Claude Code
//! child dies, and says nothing while the session is idle, so each session is
//! asked for its `session/status` at a fixed interval for its whole life.
//!
//! The probe thread sleeps and waits for replies on one channel, and the
//! session's [`Core`] sends on it when the session stops or ends. So it wakes
//! at once from both, and never needs the reader thread in order to exit.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::acp::{AcpError, Connection, METHOD_NOT_FOUND, Reply, session_status};

use super::agent_gone::{is_agent_gone, log_fields};
use super::events::{Core, EndReason};
use super::process;

/// How often a real session is probed.
pub(crate) const INTERVAL: Duration = Duration::from_secs(10);
/// The one status of a session whose Claude Code lives.
const OPEN: &str = "open";
/// How much of any other status is logged: it is outside text.
const LOGGED_STATUS_CHARS: usize = 32;
/// How long a failed write waits for the session to end by itself: an adapter
/// that just exited is still to be reaped, and that end carries its exit code.
const EXIT_GRACE: Duration = process::POLL.saturating_mul(10);

/// The probe a session is started with.
#[derive(Debug, Clone)]
pub(crate) struct ProbeSpec {
    pub interval: Duration,
    /// Names the harness in the log.
    pub harness_id: String,
}

/// A session's probe thread. Dropping it wakes the thread to exit;
/// [`join`](Self::join) also waits for that.
pub(super) struct Probe {
    core: Arc<Core>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Probe {
    /// `None` when the session already ended, or the thread did not start.
    pub(super) fn start(
        spec: ProbeSpec,
        conn: Connection,
        core: &Arc<Core>,
        session_id: String,
    ) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        if !core.watch(tx.clone()) {
            return None;
        }
        let thread_core = Arc::clone(core);
        let spawned = std::thread::Builder::new()
            .name("skein-acp-probe".into())
            .spawn(move || run(&spec, &conn, &thread_core, &session_id, &tx, &rx));
        match spawned {
            Ok(thread) => Some(Self {
                core: Arc::clone(core),
                thread: Mutex::new(Some(thread)),
            }),
            Err(e) => {
                tracing::warn!(error = %e, "structured: probe thread did not start");
                None
            }
        }
    }

    /// Wake the thread and wait for it. Returns at once on the probe thread
    /// itself (an `ended` it delivered may call `stop`).
    pub(super) fn join(&self) {
        self.core.wake_probe();
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(thread) = thread
            && thread.thread().id() != std::thread::current().id()
            && thread.join().is_err()
        {
            tracing::warn!("structured: probe thread panicked");
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.core.wake_probe();
    }
}

fn run(
    spec: &ProbeSpec,
    conn: &Connection,
    core: &Core,
    session_id: &str,
    tx: &Sender<Reply>,
    rx: &Receiver<Reply>,
) {
    let harness = spec.harness_id.as_str();
    while sleep(rx, spec.interval) {
        let result = session_status(conn, session_id, tx, rx);
        if core.is_over() {
            return;
        }
        match result {
            Ok(status) if status == OPEN => {}
            Ok(status) => {
                let status: String = status.chars().take(LOGGED_STATUS_CHARS).collect();
                tracing::warn!(
                    harness = %harness,
                    status = ?status,
                    "structured: session is no longer open, ending it"
                );
                core.end(None, EndReason::AgentGone);
                return;
            }
            Err(AcpError::Closed) => return,
            // Stdin is broken: no prompt can reach the adapter again. Unless it
            // is exiting, it lives on and nothing else ends the session.
            Err(AcpError::Io(_)) => {
                if !sleep(rx, EXIT_GRACE) {
                    return;
                }
                tracing::warn!(
                    harness = %harness,
                    "structured: cannot write to the adapter, ending the session"
                );
                core.end(None, EndReason::Disconnected);
                return;
            }
            Err(e) if is_agent_gone(&e) => {
                let (error, rpc_code) = log_fields(&e);
                tracing::warn!(
                    harness = %harness,
                    error,
                    code = rpc_code,
                    "structured: probe says the agent is gone, ending the session"
                );
                core.end_if_agent_gone(&e);
                return;
            }
            Err(AcpError::Rpc {
                code: METHOD_NOT_FOUND,
                ..
            }) => {
                tracing::warn!(
                    harness = %harness,
                    "structured: this adapter has no session/status, not probing"
                );
                return;
            }
            Err(e) => {
                let (error, rpc_code) = log_fields(&e);
                tracing::debug!(harness = %harness, error, code = rpc_code, "structured: probe failed");
            }
        }
    }
}

/// Sleep one interval; false as soon as the session woke the probe. A reply
/// that lost the race with its own timeout is discarded here.
fn sleep(rx: &Receiver<Reply>, interval: Duration) -> bool {
    let began = Instant::now();
    loop {
        match rx.recv_timeout(interval.saturating_sub(began.elapsed())) {
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) | Ok(Err(AcpError::Closed)) => return false,
            Ok(_) => {}
        }
    }
}
