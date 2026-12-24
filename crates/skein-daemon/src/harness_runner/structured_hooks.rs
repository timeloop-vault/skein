//! The callbacks of one structured session (#937, #938): permission requests,
//! updates, prompt ends and the session's own end, bound to the start that made
//! it. See `structured.rs` for the locking rules these follow.

use std::collections::BTreeMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::harness_update::HarnessUpdate;

use super::structured::StructuredState;
use super::structured_options::overlay_update;
use super::structured_seam::StructuredHandle;
use crate::acp::AcpError;
use crate::harness_phase::PhaseService;
use crate::structured::events::{EndReason, PendingPermission, SessionEnd, SessionEvents};
use crate::structured::translate::translate;
/// What one session reports to, bound to the start that made it.
pub(super) struct Hooks {
    pub(super) state: Arc<StructuredState>,
    pub(super) phase: Arc<PhaseService>,
    pub(super) harness_id: String,
    pub(super) seq: u64,
    /// An end that came before the entry was inserted.
    pub(super) early: Mutex<Option<SessionEnd>>,
    /// True once this session is over (it ended, or the runner stopped it).
    /// Held across every call into the sink and across the end handling, so a
    /// callback of THIS session (a request its reader thread still drains
    /// after the stop, an `ended` that raced a restart) either completes
    /// before [`Hooks::close`] returns or does nothing. This is what ties a
    /// sink call to one session generation: after `close`, nothing of an old
    /// session can reach the sink, the phase or a restarted session.
    pub(super) closed: Mutex<bool>,
    /// The saved options' values the adapter confirmed in this session
    /// (#963), laid over its updates. An update is published while this is
    /// held: once a writer has it, every earlier update is in the stream.
    pub(super) confirmed: Mutex<BTreeMap<String, String>>,
}

impl Hooks {
    pub(super) fn close(&self) {
        *self.closed.lock() = true;
    }
}

impl SessionEvents for Hooks {
    fn permission_requested(&self, permission: PendingPermission) -> bool {
        let closed = self.closed.lock();
        !*closed && self.state.sink().requested(&self.harness_id, permission)
    }

    fn permission_cancelled(&self, request_id: &Value) {
        let closed = self.closed.lock();
        if !*closed {
            self.state.sink().cancelled(&self.harness_id, request_id);
        }
    }

    fn prompt_finished(&self, prompt_id: u64, result: Result<String, AcpError>) {
        tracing::debug!(
            harness = %self.harness_id,
            prompt_id,
            ok = result.is_ok(),
            "structured: prompt finished"
        );
        let closed = self.closed.lock();
        if !*closed {
            let stop_reason = result.unwrap_or_else(|_| "error".to_owned());
            self.state
                .stream()
                .publish(&self.harness_id, HarnessUpdate::TurnEnded { stop_reason });
        }
    }

    fn update(&self, tag: &str, update: &Value) {
        tracing::debug!(harness = %self.harness_id, tag, "structured: update");
        let closed = self.closed.lock();
        if !*closed {
            let mut update = translate(tag, update);
            let confirmed = self.confirmed.lock();
            overlay_update(&mut update, &confirmed);
            self.state.stream().publish(&self.harness_id, update);
        }
    }

    fn history_replayed(&self) {
        let closed = self.closed.lock();
        if !*closed {
            self.state.stream().history_replayed(&self.harness_id);
        }
    }

    fn ended(&self, end: SessionEnd) {
        // Held to the end: a stop or restart of this harness closes the hooks
        // first, so an `ended` of an old session never marks the exit of a
        // newer one, and a close waits for one that is already reporting.
        let mut closed = self.closed.lock();
        if *closed {
            return;
        }
        let handle = {
            let mut entries = self.state.entries.lock();
            match entries.get_mut(&self.harness_id) {
                Some(run) if run.seq == self.seq => {
                    if run.ended.is_some() {
                        return;
                    }
                    run.ended = Some(end);
                    Arc::clone(&run.handle)
                }
                // Not inserted yet (it ended during `start`), or already
                // stopped or replaced by the runner: parked, and dropped
                // with these hooks unless the insert picks it up.
                _ => {
                    *self.early.lock() = Some(end);
                    return;
                }
            }
        };
        *closed = true;
        tracing::info!(
            harness = %self.harness_id,
            code = ?end.exit_code,
            reason = ?end.reason,
            "structured: session ended"
        );
        self.phase.exited(&self.harness_id, end.exit_code);
        self.state.sink().session_ended(&self.harness_id);
        let reason = match end.reason {
            EndReason::Exited => "exited",
            EndReason::Disconnected => "disconnected",
            EndReason::Stopped => "stopped",
        };
        self.state.stream().session_ended(&self.harness_id, reason);
        // The adapter is gone or going; `stop` reaps what is left and can
        // wait on it, so not on this thread. Registered BEFORE `closed` is
        // released (lock order `closed` then `reapers`; nothing takes them the
        // other way round): a `stop_structured` that sees the close complete
        // and a following start's `join_reapers` then always find the reaper.
        reap_in_background(&self.state, &self.harness_id, handle);
        drop(closed);
    }
}

/// `handle.stop()` on its own thread. The thread is kept in `state.reapers`:
/// a start of the same harness joins it, so it waits for the old adapter to be
/// gone (the new session may resume the same Claude session id).
pub(super) fn reap_in_background(
    state: &StructuredState,
    harness_id: &str,
    handle: Arc<dyn StructuredHandle>,
) {
    let spawned = std::thread::Builder::new()
        .name("skein-structured-reap".to_owned())
        .spawn(move || handle.stop());
    match spawned {
        Ok(reaper) => {
            let mut reapers = state.reapers.lock();
            reapers.retain(|_, list| {
                list.retain(|r| !r.is_finished());
                !list.is_empty()
            });
            reapers
                .entry(harness_id.to_owned())
                .or_default()
                .push(reaper);
        }
        Err(e) => {
            tracing::warn!(harness = %harness_id, error = %e, "structured: could not start the reaper thread");
        }
    }
}
