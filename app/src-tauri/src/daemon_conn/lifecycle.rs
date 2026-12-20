//! Stopping, asking and restarting the daemon on the app's behalf.

use std::time::Duration;

use skein_client::{Client, ConnectError};
use skein_daemon::transport::DaemonLink;
use skein_proto::request::DaemonRequest;
use skein_proto::wire::{ClientKind, Hello};
use skein_proto::{DaemonStatus, Reply, Request};

use super::swap_link::NOT_CONNECTED;
use super::{DaemonState, Supervisor};

pub(super) fn decode(reply: Reply) -> Result<DaemonStatus, String> {
    match reply {
        Reply::Json(v) => {
            serde_json::from_value(v).map_err(|e| format!("undecodable daemon status: {e}"))
        }
        Reply::Bytes(_) => Err("the daemon answered with bytes, expected json".to_owned()),
    }
}

/// How long a failed `Stop` waits for the connection to be seen closed.
const CLOSE_GRACE: Duration = Duration::from_millis(100);

impl Supervisor {
    /// The daemon's pid and the harnesses it has running.
    ///
    /// # Errors
    /// Not connected, or the daemon refused or answered nonsense. In a build
    /// mismatch no link is installed, so a short-lived client asks (the UI
    /// names the running harnesses before offering a restart); in a protocol
    /// mismatch the daemon refuses the hello and this stays an error.
    pub(crate) async fn status(&self) -> Result<DaemonStatus, String> {
        if self.is_build_mismatch() {
            return decode(self.ask_extra(DaemonRequest::Status).await?);
        }
        let link = self.0.link.get().ok_or(NOT_CONNECTED)?;
        let reply = link
            .request(Request::Daemon(DaemonRequest::Status), None)
            .await?;
        decode(reply)
    }

    /// Stops the daemon for good (an update install, quit): `Stopped` is set
    /// first so the close is not taken for a crash, then `Stop` is sent and
    /// the daemon is waited for until its connection is closed and nothing
    /// answers at the endpoint. Returns the harnesses that were running.
    ///
    /// # Errors
    /// Not connected (state unchanged), the daemon refused (state restored),
    /// or it was still there after the stop timeout (state stays stopped).
    pub(crate) async fn stop(&self, reason: &str) -> Result<DaemonStatus, String> {
        self.require_local()?;
        let stopped = DaemonState::Stopped {
            reason: reason.to_owned(),
        };
        // A daemon that closed before its reply arrived did stop; what it was
        // running is then unknown.
        let status = self.end(stopped).await?;
        Ok(status.unwrap_or(DaemonStatus {
            pid: 0,
            daemon_id: String::new(),
            host_name: String::new(),
            running: Vec::new(),
        }))
    }

    /// Ends the connected daemon with `during` as the state in the meantime:
    /// it is set before `Stop` is sent, so the close that follows is not taken
    /// for a crash. `None` is a daemon that closed without answering.
    pub(super) async fn end(&self, during: DaemonState) -> Result<Option<DaemonStatus>, String> {
        self.require_local()?;
        let inner = &self.0;
        let link = inner.link.get().ok_or(NOT_CONNECTED)?;
        let client = inner.client.lock().clone().ok_or(NOT_CONNECTED)?;
        let previous = self.state();
        self.set_state(&during);
        let sent = link
            .request(Request::Daemon(DaemonRequest::Stop), None)
            .await;
        let status = match sent.and_then(decode) {
            Ok(status) => Some(status),
            Err(e) => {
                // A refusal leaves the connection up: put the state back.
                let closed = tokio::time::timeout(CLOSE_GRACE, client.closed())
                    .await
                    .is_ok();
                if !closed {
                    self.set_state(&previous);
                    return Err(e);
                }
                None
            }
        };
        let gone = tokio::time::timeout(inner.timings.stop_timeout, async {
            client.closed().await;
            self.wait_until_unreachable().await;
        })
        .await;
        inner.link.set(None);
        *inner.client.lock() = None;
        gone.map_err(|_| {
            format!(
                "the daemon was still running {} s after the stop",
                inner.timings.stop_timeout.as_secs()
            )
        })?;
        Ok(status)
    }

    /// Polls until a fresh connect finds nothing listening.
    pub(super) async fn wait_until_unreachable(&self) {
        // No capabilities: a probe must not count as a design-capable client.
        let probe = || Hello::new(ClientKind::App, vec![]);
        loop {
            match Client::connect(&self.0.endpoint, probe()).await {
                Err(ConnectError::NotRunning) => return,
                Ok(_) | Err(_) => tokio::time::sleep(self.0.timings.poll_every).await,
            }
        }
    }

    /// Connects (starting skeind, for the local daemon) from `stopped`,
    /// `failed`, `mismatch` or `refused`; in any other state it does nothing
    /// and returns the current one. For a remote daemon it is the explicit
    /// retry: a new connect attempt that, when it fails as offline, goes on
    /// retrying by the remote backoff ([`Supervisor::connect_remote`]).
    pub(crate) async fn start(&self) -> DaemonState {
        match self.state() {
            DaemonState::Stopped { .. }
            | DaemonState::Failed { .. }
            | DaemonState::Mismatch { .. }
            | DaemonState::Refused { .. } => {
                if self.0.kind.is_local() {
                    self.connect_or_start().await
                } else {
                    self.connect_remote().await
                }
            }
            other => other,
        }
    }
}
