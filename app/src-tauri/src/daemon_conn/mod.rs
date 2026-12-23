//! The app's side of its connections to skeind (#800, #985): one supervisor
//! per daemon, each with a swappable link the commands go through. A
//! supervisor connects (starting skeind when none runs, for the local
//! daemon), subscribes events, serves the daemon's calls, starts the tray
//! helper and reconnects when the connection drops. The [`DaemonSet`] holds
//! them and finds one by daemon id.
//!
//! The pieces: `set` (the daemons, by id), `swap_link` (one daemon's link
//! slot), `state` (what the webview is told, on `skein://daemon-state`),
//! `supervisor` (connect, adopt, the reconnect loop), `lifecycle` (stop,
//! status, start), `tagging` (the daemon id on every forwarded event) and
//! `launcher` (the production seams). Everything the supervisor touches outside the socket
//! is injected through [`Seams`], so tests need no Tauri app and start no
//! real process.

mod launcher;
mod lifecycle;
mod process;
mod reconnect;
mod remote;
mod restart;
mod set;
mod state;
mod stopping;
mod supervisor;
mod swap_link;
mod tagging;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use skein_client::CallReceiver;
use skein_daemon::event_sink::SharedEventSink;

pub(crate) use crate::daemon_proc::ChildWatch;

pub(crate) use launcher::{for_app, remote_seams};
pub(crate) use process::DaemonProcess;
pub(crate) use set::DaemonSet;
#[cfg(test)]
pub(crate) use state::MismatchKind;
pub(crate) use state::RefusedReason;
pub(crate) use state::{DaemonState, DaemonStateEvent};
pub(crate) use supervisor::{Config, Supervisor};

/// Which daemon a supervisor looks after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DaemonKind {
    /// The one on this machine, started and stopped by the app: the exact
    /// build must match, and the tray helper is started with it.
    Local,
    /// A daemon the app only connects to. `daemon_id` is the id it was
    /// configured with; a daemon that answers with another one is refused.
    /// Never started, stopped or restarted from here, and any build of it is
    /// accepted as long as the protocol matches (D4 of docs/skeind-p3-design.md).
    Remote { daemon_id: String },
}

impl DaemonKind {
    pub(crate) fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }
}

/// Starts the helper executables. Both calls are quick and may block briefly.
pub(crate) trait Launcher: Send + Sync {
    /// Starts skeind detached. It is not an error for one to be starting
    /// already: the new process then finds the data dir locked and exits.
    ///
    /// The returned watch reports how it ended and what it wrote to stderr
    /// (#895), for the "did not start" message.
    fn start_daemon(&self) -> Result<ChildWatch, String>;
    /// Starts the tray helper; it exits quietly when one runs already.
    fn start_tray(&self) -> Result<(), String>;
}

/// Receives every state change of every daemon (production: emits
/// `skein://daemon-state`).
pub(crate) type StateEmitter = Arc<dyn Fn(&DaemonStateEvent) + Send + Sync>;

/// Takes over the daemon-to-client calls of one connection, given the id of
/// the daemon that makes them.
pub(crate) type CallServer = Arc<dyn Fn(String, CallReceiver) + Send + Sync>;

/// What the supervisor needs from outside the socket.
#[derive(Clone)]
pub(crate) struct Seams {
    pub launcher: Arc<dyn Launcher>,
    /// Ends a daemon that cannot be asked to stop (protocol mismatch).
    pub process: Arc<dyn DaemonProcess>,
    pub emit: StateEmitter,
    /// Where the daemon's events are forwarded, each tagged with its daemon.
    pub events: SharedEventSink,
    pub serve_calls: CallServer,
}

/// The waits, adjustable so tests do not take seconds.
#[derive(Debug, Clone)]
pub(crate) struct Timings {
    /// Between connect attempts while a started daemon comes up (and while
    /// waiting for a stopped one to be gone).
    pub poll_every: Duration,
    /// How long a started daemon gets to accept a connection.
    pub start_timeout: Duration,
    /// Waits after a failed reconnect; the last one repeats forever.
    pub backoff: Vec<Duration>,
    /// The same for a remote daemon, which is retried while offline: it ends
    /// at 30 s (docs/skeind-p3-design.md, "offline").
    pub remote_backoff: Vec<Duration>,
    /// How long `stop` waits for the daemon to be really gone.
    pub stop_timeout: Duration,
}

impl Timings {
    /// The waits between failed attempts for a daemon of `kind`.
    pub(crate) fn backoff_for(&self, kind: &DaemonKind) -> &[Duration] {
        if kind.is_local() {
            &self.backoff
        } else {
            &self.remote_backoff
        }
    }
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            poll_every: Duration::from_millis(50),
            start_timeout: Duration::from_secs(30),
            backoff: [1, 2, 5].map(Duration::from_secs).to_vec(),
            remote_backoff: [1, 2, 5, 10, 30].map(Duration::from_secs).to_vec(),
            stop_timeout: Duration::from_secs(20),
        }
    }
}
