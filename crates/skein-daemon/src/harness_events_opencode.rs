//! opencode event-stream adapter — epic #50 L2c-2.
//!
//! opencode's TUI embeds an HTTP server (each invocation gets its own
//! port — Skein pins it via `--port <N>`). `GET /event` returns a
//! Server-Sent Events stream of session activity. We subscribe, parse
//! `data: {json}\n\n` framing, and emit a small `OpencodeEvent` enum
//! the frontend translates into harness-activity phase transitions.
//!
//! The authoritative "opencode is awaiting user input" signal is the
//! `session.status` event with `properties.status.type === "idle"`.
//! `"busy"` means a turn is running. See `docs/epic-50-l2c-2-recon.md`
//! for the full event catalog observed in a real session.
//!
//! Reconnect: tied to manager lifetime. While the harness is alive,
//! we keep trying to (re)connect with exponential backoff capped at
//! 30 s. Detach (`LiveTerminal` cleanup → `opencode_events_detach`)
//! stops the loop. opencode's own crash → PTY exit → frontend tears
//! us down anyway, so we don't need a "max attempts" budget.

mod connection;
mod frames;
mod session;
mod v2;

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::db::Database;
use crate::harness_actions_opencode;
use connection::run_adapter;

pub use skein_proto::streams::OpencodeEvent;

/// One live adapter. Holds the cancellation signal (dropping fires
/// it via the `Notify` so the background task wakes up and exits)
/// and the task handle for completeness.
struct Adapter {
    cancel: Arc<Notify>,
    _handle: JoinHandle<()>,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // Tell the background loop to give up its current sleep /
        // pending reqwest call and exit. The Notify is shared with
        // the task; this is the standard tokio "cancel this task"
        // pattern without pulling in tokio_util's CancellationToken.
        self.cancel.notify_one();
    }
}

/// Cloning shares the same adapters (#731: the harness runner holds a clone).
#[derive(Clone)]
pub struct OpencodeEventsManager {
    inner: Arc<Mutex<HashMap<String, Adapter>>>,
    db: Arc<Database>,
    /// Frontend emitter for live action rows. `None` in tests.
    /// Issue #80 D1.
    events: Option<crate::event_sink::SharedEventSink>,
}

impl OpencodeEventsManager {
    pub fn new(db: Arc<Database>, events: crate::event_sink::SharedEventSink) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            db,
            events: Some(events),
        }
    }

    /// Start watching opencode's SSE stream on `127.0.0.1:<port>`.
    /// `on_event` fires for every parsed event. Spawns a tokio task
    /// that owns the reqwest connection + reconnect loop; cancelled
    /// by `detach` (or `Drop`).
    ///
    /// `room_id` stamps every persisted action row (issue #80).
    /// `session_id` enables backfill from the opencode `SQLite` DB —
    /// `None` for fresh sessions (backfill will happen once the SSE
    /// `session.created` event fires; fresh sessions have no history
    /// anyway).
    ///
    /// Idempotent: re-attaching the same `harness_id` cancels the
    /// previous adapter first.
    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    pub fn attach<F>(
        &self,
        harness_id: String,
        room_id: String,
        cwd: String,
        port: u16,
        session_id: Option<String>,
        rejoin: bool,
        on_event: F,
    ) where
        F: Fn(OpencodeEvent) + Send + Sync + 'static,
    {
        {
            let mut inner = self.inner.lock();
            inner.remove(&harness_id);
        }
        // Backfill from opencode's SQLite when we know the session.
        if let Some(sid) = &session_id {
            let max_ts = self
                .db
                .recent_harness_actions_by_harness(&harness_id, -1, 1)
                .ok()
                .and_then(|rows| rows.into_iter().next())
                .map_or(0, |r| r.timestamp_ms);
            harness_actions_opencode::backfill_from_db(
                sid,
                &harness_id,
                &room_id,
                max_ts,
                &self.db,
            );
        }
        let cancel = Arc::new(Notify::new());
        let cancel_for_task = Arc::clone(&cancel);
        let on_event = Arc::new(on_event);
        let db = Arc::clone(&self.db);
        let events = self.events.clone();
        let hid = harness_id.clone();
        let rid = room_id;
        let handle = tokio::spawn(async move {
            run_adapter(
                port,
                cancel_for_task,
                on_event,
                db,
                events,
                hid,
                rid,
                cwd,
                session_id,
                rejoin,
            )
            .await;
        });
        self.inner.lock().insert(
            harness_id,
            Adapter {
                cancel,
                _handle: handle,
            },
        );
    }

    /// Start watching a v2 sidecar's `GET /api/event` (#677) with Basic
    /// auth. Emits the same `OpencodeEvent`s as `attach`. Shares `inner`, so
    /// `detach` and re-attach idempotency cover both. With a known session
    /// the harness's stored history is backfilled first (deduped by `source`,
    /// so every re-attach inserts nothing already recorded), and live action
    /// rows are recorded from the stream (#678).
    #[allow(clippy::too_many_arguments)]
    pub fn attach_v2<F>(
        &self,
        harness_id: String,
        room_id: String,
        cwd: String,
        port: u16,
        password: String,
        session_id: Option<String>,
        rejoin: bool,
        on_event: F,
    ) where
        F: Fn(OpencodeEvent) + Send + Sync + 'static,
    {
        self.inner.lock().remove(&harness_id);
        if let Some(sid) = session_id.as_deref().filter(|s| !s.is_empty()) {
            harness_actions_opencode::v2::backfill_v2_from_db(sid, &harness_id, &room_id, &self.db);
        }
        let recorder = v2::ActionRecorder::new(
            Arc::clone(&self.db),
            self.events.clone(),
            harness_id.clone(),
            room_id,
            cwd,
        );
        let cancel = Arc::new(Notify::new());
        let handle = tokio::spawn(v2::run_adapter_v2(
            port,
            password,
            Arc::clone(&cancel),
            Arc::new(on_event),
            session_id,
            recorder,
            rejoin,
        ));
        self.inner.lock().insert(
            harness_id,
            Adapter {
                cancel,
                _handle: handle,
            },
        );
    }

    /// Whether an adapter is attached for `harness_id` (#732).
    pub fn is_attached(&self, harness_id: &str) -> bool {
        self.inner.lock().contains_key(harness_id)
    }

    /// Stop the adapter for `harness_id`. Idempotent.
    pub fn detach(&self, harness_id: &str) {
        // Dropping the Adapter triggers Drop → notify the task.
        self.inner.lock().remove(harness_id);
    }
}

/// The arguments of the `opencode_events_attach` command, owned.
pub struct OpencodeAttachArgs {
    pub harness_id: String,
    pub room_id: String,
    pub cwd: String,
    pub port: u16,
    pub session_id: Option<String>,
    pub sidecar_generation: Option<u64>,
    /// The process already had an adapter since its spawn and this attach
    /// replaces it (#854): the first connect announces no idle baseline.
    pub rejoin: bool,
}

/// Start the SSE subscription for a harness and stream its events into
/// `sink`. Must run inside a tokio runtime: the manager spawns the reader
/// with `tokio::spawn`. Send failures are ignored.
pub fn opencode_events_attach_impl(
    manager: &OpencodeEventsManager,
    sidecars: &crate::opencode_sidecar::OpencodeSidecarManager,
    args: OpencodeAttachArgs,
    sink: impl crate::stream_sink::StreamSink<OpencodeEvent>,
) -> Result<(), String> {
    let OpencodeAttachArgs {
        harness_id,
        room_id,
        cwd,
        port,
        session_id,
        sidecar_generation,
        rejoin,
    } = args;
    // v2 (#677): the sidecar manager, not the caller's `port`, is the source
    // of truth for where to connect and the password.
    if let Some(generation) = sidecar_generation {
        let (port, password) = sidecars
            .connect_info(&harness_id, generation)
            .ok_or_else(|| "no live opencode sidecar for this harness".to_owned())?;
        manager.attach_v2(
            harness_id,
            room_id,
            cwd,
            port,
            password,
            session_id,
            rejoin,
            move |event| {
                let _ = sink.send(event);
            },
        );
        return Ok(());
    }
    manager.attach(
        harness_id,
        room_id,
        cwd,
        port,
        session_id,
        rejoin,
        move |event| {
            let _ = sink.send(event);
        },
    );
    Ok(())
}

#[cfg(test)]
use connection::{StreamError, emit_connect_events, stream_events};
#[cfg(test)]
use frames::{process_buffer, should_emit_prompt};
#[cfg(test)]
use session::{decide_root_session_prompted, is_valid_session_id, seed_own_session_root};
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
mod tests;
