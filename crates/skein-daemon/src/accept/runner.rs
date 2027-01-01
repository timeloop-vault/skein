//! A listener task and where it stands.

use std::net::SocketAddr;

use skein_proto::accept::AcceptState;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Net {
    Off,
    /// Off because the check refused; the next change tries again.
    Refused,
    /// Wanted, no listener open, the next attempt not yet answered. Never
    /// shown as off: a client would take that for a turn-off (#1210).
    Pending,
    Retrying(String),
    Listening(SocketAddr),
}

impl Net {
    /// The status's `state`, `listening` and retry error.
    pub(super) fn shown(&self) -> (AcceptState, Option<String>, Option<String>) {
        match self {
            Self::Off | Self::Refused => (AcceptState::Off, None, None),
            Self::Pending => (AcceptState::Retrying, None, None),
            Self::Retrying(e) => (AcceptState::Retrying, None, Some(e.clone())),
            Self::Listening(a) => (AcceptState::Listening, Some(a.to_string()), None),
        }
    }
}

/// A listener task, retrying or serving.
pub(super) struct Runner {
    /// The address asked for.
    pub(super) addr: SocketAddr,
    pub(super) close: oneshot::Sender<()>,
    pub(super) task: JoinHandle<()>,
}

impl Runner {
    /// Closes the listener and its connections; returns when it has.
    pub(super) async fn close(self) {
        let _ = self.close.send(());
        if let Err(e) = self.task.await {
            tracing::warn!(error = %e, "the network listener ended abnormally");
        }
    }
}
