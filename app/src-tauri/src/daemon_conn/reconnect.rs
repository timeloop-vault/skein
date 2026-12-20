//! Reacting to a connection that ended: each generation is watched by its own
//! task, and only the current one acts.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use skein_client::{Client, CloseReason};
use tokio::sync::mpsc;

use super::DaemonState;
use super::remote::{refused_by_close, wait_after};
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

    /// [`Supervisor::on_closed`] with the host's close reason given. Only a
    /// remote daemon is refused for one: a revoked or expired device is
    /// `refused` and never reconnected, since the same token cannot work again.
    pub(super) async fn on_closed_with(&self, generation: u64, reason: Option<CloseReason>) {
        // A daemon that announced its stop is stopped, not crashed.
        let announced = self.announced(generation);
        let refusal = reason
            .filter(|_| !self.0.kind.is_local())
            .map(refused_by_close);
        let target = match (&announced, &refusal) {
            (Some(reason), _) => stopped_state(reason),
            (None, Some(refused)) => refused.clone(),
            (None, None) => DaemonState::Reconnecting,
        };
        let current = self.set_state_if(
            |state| matches!(state, DaemonState::Connected { generation: g, .. } if *g == generation),
            &target,
        );
        let handled = announced.is_some() && matches!(self.state(), DaemonState::Stopped { .. });
        if !current && !handled {
            return;
        }
        // Unless an explicit start has adopted a newer connection meanwhile.
        if self.0.generation.load(Ordering::SeqCst) == generation {
            self.0.link.set(None);
            *self.0.client.lock() = None;
        }
        if announced.is_some() {
            tracing::info!("the daemon announced its stop; not reconnecting");
            return;
        }
        if refusal.is_some() {
            tracing::warn!("the host closed the connection on purpose; not reconnecting");
            return;
        }
        tracing::warn!("the daemon connection ended; reconnecting");
        let epoch = self.0.epoch.load(Ordering::SeqCst);
        self.retry_loop(epoch, false).await;
    }

    /// Attempts until connected, refused, mismatched, stopped, removed or
    /// taken over by an explicit connect (the epoch moved), waiting by the
    /// kind's backoff and at least what a rate-limited host asked for.
    /// `already_failed`: the caller's own attempt just failed, so wait first.
    pub(super) async fn retry_loop(&self, epoch: u64, already_failed: bool) {
        let mut failures = 0_usize;
        let mut skip_attempt = already_failed;
        loop {
            if !std::mem::take(&mut skip_attempt) {
                let DaemonState::Failed { message } = self.attempt(Entry::Reconnect(epoch)).await
                else {
                    return;
                };
                tracing::warn!(%message, "reconnecting to the daemon failed");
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
