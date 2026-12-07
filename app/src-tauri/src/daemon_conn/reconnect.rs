//! Reacting to a connection that ended: each generation is watched by its own
//! task, and only the current one acts.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use tokio::sync::mpsc;

use super::DaemonState;
use super::stopping::stopped_state;
use super::supervisor::{Closed, Entry, Inner, Supervisor};

impl Supervisor {
    /// The connection of `generation` ended. Acts only when that is the
    /// current connected generation (a stopped, restarting or superseded
    /// connection ending is not a crash): clears the link, then starts over
    /// until connected, mismatched, stopped or taken over by an explicit
    /// connect.
    pub(super) async fn on_closed(&self, generation: u64) {
        // A daemon that announced its stop is stopped, not crashed.
        let announced = self.announced(generation);
        let target = announced
            .as_deref()
            .map_or(DaemonState::Reconnecting, stopped_state);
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
        tracing::warn!("the daemon connection ended; reconnecting");
        let epoch = self.0.epoch.load(Ordering::SeqCst);
        let mut failures = 0_usize;
        loop {
            let DaemonState::Failed { message } = self.attempt(Entry::Reconnect(epoch)).await
            else {
                return;
            };
            tracing::warn!(%message, "reconnecting to the daemon failed");
            let backoff = &self.0.timings.backoff;
            let wait = backoff.get(failures).or(backoff.last()).copied();
            failures += 1;
            tokio::time::sleep(wait.unwrap_or_default()).await;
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
