//! Replacing the running daemon with this app's own (#800, design D6).
//!
//! A hello version mismatch never half-works: the app offers the same
//! restart whatever the reason it will not use the daemon. How the old one
//! is ended depends on what can still be said to it.

use std::sync::Arc;

use skein_client::Client;
use skein_proto::request::DaemonRequest;
use skein_proto::{Reply, Request};

use super::state::MismatchKind;
use super::supervisor::Entry;
use super::{DaemonState, Supervisor};
use crate::socket_calls::app_hello;

/// Shown when the old daemon could not be ended by pid.
pub(super) const CANNOT_STOP: &str = "Could not stop the old Skein daemon automatically. \
Stop it from its tray icon (Stop daemon), then press Retry.";

impl Supervisor {
    pub(super) fn is_build_mismatch(&self) -> bool {
        matches!(
            self.state(),
            DaemonState::Mismatch {
                kind: MismatchKind::Build,
                ..
            }
        )
    }

    /// One request over a short-lived extra connection, for a daemon whose
    /// hello was accepted but whose build the app will not use (no link).
    pub(super) async fn ask_extra(&self, request: DaemonRequest) -> Result<Reply, String> {
        let client = Client::connect(&self.0.endpoint, app_hello())
            .await
            .map_err(|e| e.to_string())?;
        client.request(Request::Daemon(request)).await
    }

    fn fail(&self, message: String) -> DaemonState {
        let state = DaemonState::Failed { message };
        self.set_state(&state);
        state
    }

    /// Waits for the old daemon to be gone, within the stop timeout.
    async fn gone(&self) -> Result<(), String> {
        let wait = self.0.timings.stop_timeout;
        tokio::time::timeout(wait, self.wait_until_unreachable())
            .await
            .map_err(|_| {
                format!(
                    "the old daemon was still running {} s after it was ended",
                    wait.as_secs()
                )
            })
    }

    /// Ends a daemon of another build: it still answers the app's hello, so
    /// it is asked to stop like any other.
    async fn end_by_request(&self) -> Result<(), String> {
        self.ask_extra(DaemonRequest::Stop).await?;
        self.gone().await
    }

    /// Ends a daemon that refuses the hello, by the pid it wrote, once the
    /// process is verified to be this profile's daemon.
    ///
    /// Accepted cost: that daemon skips its exit flush, so room edits from
    /// its last ~2 seconds can be lost, and on Unix its harness process
    /// groups may linger (docs/skeind-p2b-design.md, "Risks").
    async fn end_by_pid(&self) -> Result<(), String> {
        let process = Arc::clone(&self.0.seams.process);
        let ended = tokio::task::spawn_blocking(move || process.end_daemon())
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        if let Err(reason) = ended {
            tracing::warn!(%reason, "the old daemon was not ended by pid");
            return Err(CANNOT_STOP.to_owned());
        }
        self.gone().await
    }

    /// Replaces the running daemon with this app's own and returns the state
    /// it ended in. While it works the state is `reconnecting`, which the
    /// closed-watcher does not take for a crash. Concurrent calls are
    /// single-flight: the second returns the current state at once.
    ///
    /// From `connected` it ends the daemon (state `reconnecting` throughout,
    /// never `stopped`; a daemon that closes before answering counts) then connects; from a build
    /// mismatch the old daemon is asked to stop over an extra connection;
    /// from a protocol mismatch it is ended by pid, only when verified (else
    /// `failed` with [`CANNOT_STOP`]); from `failed` or `stopped` it is
    /// `start()`. While connecting or reconnecting it does nothing. A remote
    /// daemon is never restarted from here: it changes nothing.
    pub(crate) async fn restart(&self) -> DaemonState {
        if !self.0.kind.is_local() {
            // The commands refuse first (`require_local`); this keeps a
            // remote daemon safe from `end_by_pid`, which kills a local one.
            return self.state();
        }
        let Ok(_flight) = self.0.restarting.try_lock() else {
            return self.state();
        };
        let ended = match self.state() {
            DaemonState::Connected { .. } => match self.end(DaemonState::Reconnecting).await {
                Ok(_) => Ok(()),
                // A refusal restores `connected`: nothing was restarted.
                Err(_) if matches!(self.state(), DaemonState::Connected { .. }) => {
                    return self.state();
                }
                Err(e) => Err(e),
            },
            DaemonState::Mismatch { kind, .. } => {
                self.set_state(&DaemonState::Reconnecting);
                match kind {
                    MismatchKind::Build => self.end_by_request().await,
                    MismatchKind::Protocol => self.end_by_pid().await,
                }
            }
            DaemonState::Failed { .. }
            | DaemonState::Stopped { .. }
            | DaemonState::Refused { .. } => {
                return self.start().await;
            }
            other @ (DaemonState::Connecting | DaemonState::Reconnecting) => return other,
        };
        if let Err(message) = ended {
            return self.fail(message);
        }
        // `reconnecting` is set already on every path that reaches here.
        self.attempt(Entry::Restart).await
    }
}
