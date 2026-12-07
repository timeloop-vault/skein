//! The app's side of its connection to skeind (#800): a swappable link the
//! commands go through, and a supervisor that connects (starting skeind when
//! none runs), subscribes events, serves the daemon's calls, starts the tray
//! helper and reconnects when the connection drops.
//!
//! The pieces: `swap_link` (the managed `Link`), `state` (what the webview
//! is told, on `skein://daemon-state`), `supervisor` (connect, adopt, the
//! reconnect loop), `lifecycle` (stop, status, start) and `launcher` (the
//! production seams). Everything the supervisor touches outside the socket
//! is injected through [`Seams`], so tests need no Tauri app and start no
//! real process.

mod launcher;
mod lifecycle;
mod process;
mod reconnect;
mod restart;
mod state;
mod stopping;
mod supervisor;
mod swap_link;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use skein_client::CallReceiver;
use skein_daemon::event_sink::SharedEventSink;

pub(crate) use crate::daemon_proc::ChildWatch;

pub(crate) use launcher::for_app;
pub(crate) use process::DaemonProcess;
pub(crate) use state::DaemonState;
pub(crate) use supervisor::Supervisor;

/// Starts the helper executables. Both calls are quick and may block briefly.
pub(crate) trait Launcher: Send + Sync {
    /// Starts skeind detached. It is not an error for one to be starting
    /// already: the new process then loses the socket claim and exits.
    ///
    /// The returned watch reports how it ended and what it wrote to stderr
    /// (#895), for the "did not start" message.
    fn start_daemon(&self) -> Result<ChildWatch, String>;
    /// Starts the tray helper; it exits quietly when one runs already.
    fn start_tray(&self) -> Result<(), String>;
}

/// Receives every state change (production: emits `skein://daemon-state`).
pub(crate) type StateEmitter = Arc<dyn Fn(&DaemonState) + Send + Sync>;

/// Takes over the daemon-to-client calls of one connection.
pub(crate) type CallServer = Arc<dyn Fn(CallReceiver) + Send + Sync>;

/// What the supervisor needs from outside the socket.
#[derive(Clone)]
pub(crate) struct Seams {
    pub launcher: Arc<dyn Launcher>,
    /// Ends a daemon that cannot be asked to stop (protocol mismatch).
    pub process: Arc<dyn DaemonProcess>,
    pub emit: StateEmitter,
    /// Where the daemon's events are forwarded.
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
    /// How long `stop` waits for the daemon to be really gone.
    pub stop_timeout: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            poll_every: Duration::from_millis(50),
            start_timeout: Duration::from_secs(30),
            backoff: [1, 2, 5].map(Duration::from_secs).to_vec(),
            stop_timeout: Duration::from_secs(20),
        }
    }
}
