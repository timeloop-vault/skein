//! The daemon announcing its own stop (`skein://daemon-stopping`).
//!
//! The event is forwarded to the webview like any other and also told to the
//! supervisor. What it means depends on the kind (#1028). The local daemon is
//! `stopped`, so the close that follows is not taken for a crash. A remote one
//! stays `connected` until the close, which is then handled like any lost
//! link (`reconnect.rs`): the announcement is only used for the log line.
//!
//! Race-safety: the announcement is only *recorded* here, against the
//! generation of the connection it arrived on (a tee per connection knows its
//! generation, so a superseded connection's event is ignored by comparing
//! generations later). A local daemon's state moves by the same
//! compare-and-set as every other change, in two places that both see the
//! record: here, when the state is still `connected` for that generation, and
//! in `on_closed`, which picks `stopped` instead of `reconnecting` for an
//! announced generation. The second covers an event that beats `connected`
//! being stored, or a close that beats the event's delivery. The app's own
//! `stop`/`restart` set their state before sending `Stop`, so the
//! compare-and-set finds a state other than `connected` and leaves it alone.

use std::sync::{Arc, Weak};

use skein_daemon::event_sink::{EventSink, SharedEventSink, Stamped};
use skein_daemon::lifecycle::DAEMON_STOPPING_EVENT;

use super::supervisor::Inner;
use super::tagging::DaemonTagged;
use super::{DaemonState, Supervisor};

/// What the user is told when the local daemon stopped on purpose.
pub(super) fn stopped_state(reason: &str) -> DaemonState {
    DaemonState::Stopped {
        reason: format!("The Skein daemon was stopped ({reason})."),
    }
}

/// The event sink handed to one connection's subscription.
pub(super) struct StoppingTee {
    pub(super) inner: SharedEventSink,
    pub(super) supervisor: Weak<Inner>,
    pub(super) generation: u64,
}

impl EventSink for StoppingTee {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        let announced = (event == DAEMON_STOPPING_EVENT).then(|| payload.clone());
        let sent = self.inner.emit_json(event, payload);
        if let (Some(payload), Some(inner)) = (announced, self.supervisor.upgrade()) {
            Supervisor(inner).on_stopping(self.generation, &payload);
        }
        sent
    }

    fn current_seq(&self) -> u64 {
        self.inner.current_seq()
    }

    fn stamp_json(&self, event: &str, payload: String) -> Stamped {
        self.inner.stamp_json(event, payload)
    }

    fn deliver_json(&self, event: &str, stamped: Stamped) -> Result<(), String> {
        self.inner.deliver_json(event, stamped)
    }
}

impl Supervisor {
    /// Wraps the app's event sink for the connection about to be adopted:
    /// every event is tagged with `daemon` (its id) on the way through.
    pub(super) fn tee_for(&self, generation: u64, daemon: &str) -> SharedEventSink {
        Arc::new(StoppingTee {
            inner: Arc::new(DaemonTagged {
                inner: Arc::clone(&self.0.seams.events),
                daemon: daemon.to_owned(),
            }),
            supervisor: Arc::downgrade(&self.0),
            generation,
        })
    }

    /// The daemon of `generation` said it is stopping.
    fn on_stopping(&self, generation: u64, payload: &str) {
        let reason = serde_json::from_str::<serde_json::Value>(payload)
            .ok()
            .and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(str::to_owned))
            .unwrap_or_else(|| "no reason given".to_owned());
        *self.0.announced.lock() = Some((generation, reason.clone()));
        if !self.is_local() {
            return;
        }
        self.set_state_if(
            |state| matches!(state, DaemonState::Connected { generation: g, .. } if *g == generation),
            &stopped_state(&reason),
        );
    }

    /// The reason the daemon of `generation` announced, if it did.
    pub(super) fn announced(&self, generation: u64) -> Option<String> {
        match &*self.0.announced.lock() {
            Some((g, reason)) if *g == generation => Some(reason.clone()),
            _ => None,
        }
    }
}
