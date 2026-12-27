//! The daemon's own lifecycle (#798): the stop signal a standalone process
//! listens to, the list of what is running and the one clean-shutdown
//! sequence. The embedded daemon (the Tauri app) never calls `listen`, so a
//! stop request is refused there.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use skein_proto::lifecycle::{DaemonStatus, RunningHarness};
use tokio::sync::watch;

use crate::daemon::Daemon;
use crate::event_sink::EventSink;
use crate::harness_runner::HarnessRunner;
use crate::room_store::RoomStore;

/// The event a daemon broadcasts once, just before it closes its clients'
/// connections on an intentional stop. Payload: `{"reason": <string>}`. A
/// client that sees it before its socket closes must not restart the daemon.
pub const DAEMON_STOPPING_EVENT: &str = "skein://daemon-stopping";

/// Shared by the daemon and the dispatcher.
pub struct Lifecycle {
    listening: AtomicBool,
    stopping: AtomicBool,
    announced: AtomicBool,
    /// `Some(reason)` once a stop was requested; a watch keeps the value, so
    /// a request made before the listener awaits is not lost.
    tx: watch::Sender<Option<String>>,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl Lifecycle {
    #[must_use]
    pub fn new() -> Self {
        Self {
            listening: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            announced: AtomicBool::new(false),
            tx: watch::channel(None).0,
        }
    }

    /// This process honours stop requests; the returned listener resolves
    /// when one arrives.
    #[must_use]
    pub fn listen(&self) -> StopListener {
        self.listening.store(true, Ordering::SeqCst);
        StopListener {
            rx: self.tx.subscribe(),
        }
    }

    /// Ask the process to stop.
    ///
    /// # Errors
    /// Nobody called [`listen`](Self::listen): the daemon is embedded.
    pub fn request_stop(&self, reason: &str) -> Result<(), String> {
        if !self.listening.load(Ordering::SeqCst) {
            return Err(
                "this daemon is embedded in the app and cannot be stopped by request".to_owned(),
            );
        }
        // The stop is set first so it can never depend on logging (#908).
        self.stopping.store(true, Ordering::SeqCst);
        // `send_replace` stores the value even with no receiver alive.
        self.tx.send_replace(Some(reason.to_owned()));
        tracing::info!(reason, "daemon: stop requested");
        Ok(())
    }

    /// A stop was requested or the shutdown sequence has begun.
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn mark_stopping(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }
}

/// Resolves once a stop was requested.
pub struct StopListener {
    rx: watch::Receiver<Option<String>>,
}

impl StopListener {
    /// Wait for a stop request; returns its reason. A request made before
    /// this is awaited resolves at once.
    pub async fn requested(&mut self) -> String {
        match self.rx.wait_for(Option::is_some).await {
            Ok(v) => v.clone().unwrap_or_default(),
            // The lifecycle is gone: the daemon is being torn down.
            Err(_) => "daemon dropped".to_owned(),
        }
    }
}

/// What a [`Daemon::shutdown`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownReport {
    /// Harnesses that had a live process when the stop began.
    pub stopped: usize,
    /// The last room-store flush failure, if any.
    pub flush_error: Option<String>,
}

/// The runner's live harnesses with their room and harness names from the
/// store, in room order then harness order. A harness missing from the store
/// keeps empty names and goes last.
#[must_use]
pub fn running_harnesses(rooms: &RoomStore, runner: &HarnessRunner) -> Vec<RunningHarness> {
    let mut live: HashMap<String, _> = runner
        .live_harnesses()
        .into_iter()
        .map(|h| (h.harness_id.clone(), h))
        .collect();
    let mut out = Vec::with_capacity(live.len());
    for room in rooms.rooms() {
        for harness in &room.harnesses {
            if let Some(h) = live.remove(&harness.id) {
                out.push(RunningHarness {
                    harness_id: h.harness_id,
                    room_id: h.room_id,
                    room_name: room.name.clone(),
                    harness_name: harness.name.clone(),
                    kind: h.kind,
                });
            }
        }
    }
    let mut orphans: Vec<_> = live.into_values().collect();
    orphans.sort_by(|a, b| a.harness_id.cmp(&b.harness_id));
    out.extend(orphans.into_iter().map(|h| RunningHarness {
        harness_id: h.harness_id,
        room_id: h.room_id,
        room_name: String::new(),
        harness_name: String::new(),
        kind: h.kind,
    }));
    out
}

impl Daemon {
    /// A snapshot of this daemon: pid and what is running.
    #[must_use]
    pub fn status(&self) -> DaemonStatus {
        DaemonStatus {
            pid: std::process::id(),
            daemon_id: self.identity.daemon_id.clone(),
            host_name: self.identity.host_name.clone(),
            running: running_harnesses(&self.rooms, &self.harness_runner),
        }
    }

    /// The clean stop: nothing starts any more, the dialed peer links are
    /// ended for good, pending room writes are
    /// flushed, every harness process tree and sidecar is stopped, rooms are
    /// flushed again. No stored record changes, so the next start resumes
    /// the same harnesses. Blocking; idempotent; never panics.
    pub fn shutdown(&self) -> ShutdownReport {
        self.lifecycle.mark_stopping();
        self.announce_stopping("shutdown");
        // Early, so that no peer asks anything of a stopping daemon. The mail
        // router first: its attempts must not be recorded as failed because
        // we ended the links under them.
        self.mail_router.stop();
        self.peer_refresher.stop();
        self.peer_links.stop();
        self.harness_runner.begin_shutdown();
        let mut flush_error = self.flush_rooms("before stopping harnesses");
        let stopped = self.harness_runner.stop_all();
        self.sidecars.stop_all();
        if let Some(e) = self.flush_rooms("after stopping harnesses") {
            flush_error = Some(e);
        }
        tracing::info!(
            stopped,
            flush_failed = flush_error.is_some(),
            "daemon: shutdown complete"
        );
        ShutdownReport {
            stopped,
            flush_error,
        }
    }

    /// Broadcast [`DAEMON_STOPPING_EVENT`] once per daemon (later calls do
    /// nothing, so the first reason wins). The event is queued on every
    /// subscribed connection before this returns; call it before the socket
    /// server is told to close, whose flush window then writes it out.
    pub fn announce_stopping(&self, reason: &str) {
        if self.lifecycle.announced.swap(true, Ordering::SeqCst) {
            return;
        }
        let payload = serde_json::json!({ "reason": reason }).to_string();
        if let Err(e) = self.event_seq.emit_json(DAEMON_STOPPING_EVENT, payload) {
            tracing::warn!(error = %e, "daemon: announcing the stop failed");
        }
    }

    fn flush_rooms(&self, when: &str) -> Option<String> {
        match self.rooms.flush() {
            Ok(()) => None,
            Err(e) => {
                tracing::warn!(error = %e, when, "daemon: room flush failed");
                Some(e)
            }
        }
    }
}

#[cfg(test)]
mod tests;
