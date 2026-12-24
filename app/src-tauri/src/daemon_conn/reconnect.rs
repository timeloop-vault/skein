//! Reacting to a connection that ended: each generation is watched by its own
//! task, and only the current one acts.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use skein_client::{Client, CloseReason};
use tokio::sync::mpsc;

use super::DaemonState;
use super::remote::{after_close, wait_after};
use super::stopping::stopped_state;
use super::supervisor::{Closed, Entry, Inner, Supervisor};

impl Supervisor {
    /// The connection of `generation` ended. Acts only when that is the
    /// current connected generation (a stopped, restarting or superseded
    /// connection ending is not a crash): clears the link, then starts over
    /// until connected, mismatched, stopped or taken over by an explicit
    /// connect.
    pub(super) async fn on_closed(&self, generation: u64) {
        // The connection is still in `client` (only a stop, a restart or a
        // newer adopt replaces it, and the generation check covers those), so
        // its close reason is read from there: the watcher future holds no
        // client handle, which would keep a removed host's socket open.
        let reason = if self.0.generation.load(Ordering::SeqCst) == generation {
            self.0.client.lock().as_ref().and_then(Client::close_reason)
        } else {
            None
        };
        self.on_closed_with(generation, reason).await;
    }

    /// [`Supervisor::on_closed`] with the host's close reason given. What the
    /// end of the connection means depends on the kind, see [`End`].
    pub(super) async fn on_closed_with(&self, generation: u64, reason: Option<CloseReason>) {
        let announced = self.announced(generation);
        let end = self.end_of(announced.as_deref(), reason);
        let target = match &end {
            End::Stopped(state) | End::Refused(state) | End::Replaced(state) => state.clone(),
            End::Lost => DaemonState::Reconnecting,
        };
        let current = self.set_state_if(
            |state| matches!(state, DaemonState::Connected { generation: g, .. } if *g == generation),
            &target,
        );
        // An announced stop may have moved the state already (`on_stopping`).
        let handled =
            matches!(end, End::Stopped(_)) && matches!(self.state(), DaemonState::Stopped { .. });
        if !current && !handled {
            return;
        }
        // Unless an explicit start has adopted a newer connection meanwhile.
        if self.0.generation.load(Ordering::SeqCst) == generation {
            self.0.link.set(None);
            *self.0.client.lock() = None;
        }
        let (daemon, local) = (self.log_id(), self.is_local());
        match end {
            End::Stopped(_) => {
                tracing::info!(%daemon, local, "the daemon announced its stop; not reconnecting");
                return;
            }
            End::Refused(_) => {
                tracing::warn!(
                    %daemon,
                    local,
                    "the host closed the connection on purpose; not reconnecting"
                );
                return;
            }
            End::Lost => {}
            End::Replaced(_) => {
                tracing::warn!(%daemon, local, "the host replaced this connection; reconnecting");
                let epoch = self.0.epoch.load(Ordering::SeqCst);
                // `failed` already: wait before the first attempt.
                self.retry_loop(epoch, true).await;
                return;
            }
        }
        if let Some(reason) = announced {
            tracing::warn!(
                %daemon,
                local,
                ?reason,
                "the daemon announced its stop and the connection ended; reconnecting"
            );
        } else {
            tracing::warn!(%daemon, local, "the daemon connection ended; reconnecting");
        }
        let epoch = self.0.epoch.load(Ordering::SeqCst);
        self.retry_loop(epoch, false).await;
    }

    /// The one place local and remote differ when a connection ends. A local
    /// daemon that announced its stop stays stopped. A remote one's
    /// announcement does not say whether it will come back (a restart or an
    /// update looks the same), so it is a lost link. A revoked or expired close
    /// ends the retries, since the same token cannot work again; a replaced
    /// one is retried as offline.
    fn end_of(&self, announced: Option<&str>, reason: Option<CloseReason>) -> End {
        if self.is_local() {
            announced.map_or(End::Lost, |why| End::Stopped(stopped_state(why)))
        } else {
            match reason {
                None => End::Lost,
                Some(why @ CloseReason::Replaced) => End::Replaced(after_close(why)),
                Some(why @ (CloseReason::Revoked | CloseReason::Expired)) => {
                    End::Refused(after_close(why))
                }
            }
        }
    }

    /// Attempts until connected, refused, mismatched, stopped, removed or
    /// taken over by an explicit connect (the epoch moved), waiting by the
    /// kind's backoff and at least what a rate-limited host asked for.
    /// `already_failed`: the caller's own attempt just failed, so wait first.
    pub(super) async fn retry_loop(&self, epoch: u64, already_failed: bool) {
        let mut failures = 0_usize;
        let mut skip_attempt = already_failed;
        // Every attempt of this outage, the caller's failed one included.
        let mut attempts = usize::from(already_failed);
        loop {
            if !std::mem::take(&mut skip_attempt) {
                let state = self.attempt(Entry::Reconnect(epoch)).await;
                attempts += 1;
                let message = match state {
                    DaemonState::Failed { message } => message,
                    // A moved epoch: an explicit start connected, not this loop.
                    DaemonState::Connected { .. }
                        if self.0.epoch.load(Ordering::SeqCst) == epoch =>
                    {
                        tracing::info!(
                            daemon = %self.log_id(),
                            local = self.is_local(),
                            attempts,
                            "connected to the daemon"
                        );
                        return;
                    }
                    state @ (DaemonState::Mismatch { .. } | DaemonState::Refused { .. })
                        if self.0.epoch.load(Ordering::SeqCst) == epoch =>
                    {
                        tracing::warn!(
                            daemon = %self.log_id(),
                            local = self.is_local(),
                            ?state,
                            "the daemon cannot be used; not retrying"
                        );
                        return;
                    }
                    _ => return,
                };
                tracing::warn!(
                    daemon = %self.log_id(),
                    local = self.is_local(),
                    error = ?message,
                    "reconnecting to the daemon failed"
                );
            }
            let floor = self.0.retry_floor.lock().take();
            let table = self.0.timings.backoff_for(&self.0.kind);
            let wait = wait_after(table, failures, floor);
            failures += 1;
            tokio::time::sleep(wait).await;
            // Someone connected, restarted or stopped meanwhile.
            if self.0.epoch.load(Ordering::SeqCst) != epoch
                || !matches!(self.state(), DaemonState::Failed { .. })
            {
                return;
            }
        }
    }
}

/// What the end of a connection means.
enum End {
    /// Stopped on purpose: this state, and nothing is retried.
    Stopped(DaemonState),
    /// The host refused this device: this state, and nothing is retried.
    Refused(DaemonState),
    /// Lost: `reconnecting`, with the kind's backoff and no time limit.
    Lost,
    /// A newer connection took this one's place: this `failed` state, then
    /// retried like a lost link.
    Replaced(DaemonState),
}

/// Receives each adopted connection's end and watches it on a task of its
/// own, so one generation's reconnect loop never blocks the next one's close.
/// Holds the supervisor weakly, so dropping it ends the tasks.
pub(super) async fn watch_connections(
    inner: Weak<Inner>,
    mut watching: mpsc::UnboundedReceiver<(u64, Closed)>,
) {
    while let Some((generation, closed)) = watching.recv().await {
        let inner: Weak<Inner> = Weak::clone(&inner);
        tokio::spawn(async move {
            closed.await;
            if let Some(inner) = Weak::upgrade(&inner) {
                Supervisor(Arc::clone(&inner)).on_closed(generation).await;
            }
        });
    }
}
