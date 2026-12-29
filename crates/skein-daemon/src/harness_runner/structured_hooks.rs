//! The callbacks of one structured session (#937, #938): permission requests,
//! questions, updates, prompt ends and the session's own end, bound to the start that made
//! it. See `structured.rs` for the locking rules these follow.

use std::collections::BTreeMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::harness_update::HarnessUpdate;

use super::structured::StructuredState;
use super::structured_options::overlay_update;
use super::structured_seam::StructuredHandle;
use crate::acp::{AcpError, ElicitationRequest};
use crate::harness_phase::PhaseService;
use crate::structured::agent_gone::{is_agent_gone, log_fields};
use crate::structured::events::{EndReason, PendingPermission, SessionEnd, SessionEvents};
use crate::structured::translate::translate;
/// What one session reports to, bound to the start that made it.
pub(super) struct Hooks {
    pub(super) state: Arc<StructuredState>,
    pub(super) phase: Arc<PhaseService>,
    pub(super) harness_id: String,
    pub(super) room_id: String,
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
    /// Prompts whose turn has no `turn_ended` yet (#1150); an end that is not
    /// a stop publishes theirs. Locked only while `closed` is held. Not the
    /// connection's pending prompts: the reader takes a prompt out of those
    /// before it reports it here.
    pub(super) open_turns: Mutex<usize>,
    /// The saved options' values the adapter confirmed in this session
    /// (#963), laid over its updates. An update is published while this is
    /// held: once a writer has it, every earlier update is in the stream.
    pub(super) confirmed: Mutex<BTreeMap<String, String>>,
}

impl Hooks {
    /// For the runner's own stop (and a failed start): the turns still open get
    /// no `turn_ended`, the stream's `ended` `stopped` closes them.
    pub(super) fn close(&self) {
        let mut closed = self.closed.lock();
        *closed = true;
        *self.open_turns.lock() = 0;
    }

    /// Publish a prompt's `echo` chunks and count its one turn, before the prompt is
    /// sent (its end can be reported before the send returns). False, with
    /// nothing published, once the session is over.
    pub(super) fn open_turn(&self, echo: Vec<HarnessUpdate>) -> bool {
        let closed = self.closed.lock();
        if *closed {
            return false;
        }
        *self.open_turns.lock() += 1;
        // Under `closed`, as `update` is: no agent update can come between.
        for update in echo {
            self.state.stream().publish(&self.harness_id, update);
        }
        true
    }

    /// The prompt of an [`open_turn`](Self::open_turn) could not be sent: end
    /// its turn, unless the session is over (its end then comes last).
    pub(super) fn turn_unsent(&self) {
        let closed = self.closed.lock();
        if *closed {
            return;
        }
        let mut open = self.open_turns.lock();
        if *open > 0 {
            *open -= 1;
            self.publish_turn_ended("error".to_owned());
        }
    }

    fn publish_turn_ended(&self, stop_reason: String) {
        self.state
            .stream()
            .publish(&self.harness_id, HarnessUpdate::TurnEnded { stop_reason });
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

    fn elicitation_requested(&self, request: &ElicitationRequest) -> bool {
        let closed = self.closed.lock();
        !*closed
            && self
                .state
                .questions()
                .requested(&self.harness_id, &self.room_id, request)
    }

    fn elicitation_cancelled(&self, request_id: &Value) {
        let closed = self.closed.lock();
        if !*closed {
            self.state
                .questions()
                .cancelled(&self.harness_id, request_id);
        }
    }

    fn prompt_finished(&self, prompt_id: u64, result: Result<String, AcpError>) {
        tracing::debug!(
            harness = %self.harness_id,
            prompt_id,
            ok = result.is_ok(),
            "structured: prompt finished"
        );
        if let Err(e) = &result {
            let (error, code) = log_fields(e);
            tracing::warn!(
                harness = %self.harness_id,
                prompt_id,
                error,
                code,
                agent_gone = is_agent_gone(e),
                "structured: prompt failed"
            );
        }
        let closed = self.closed.lock();
        if !*closed {
            let mut open = self.open_turns.lock();
            *open = open.saturating_sub(1);
            self.publish_turn_ended(result.unwrap_or_else(|_| "error".to_owned()));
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

    /// Every end that is not a stop publishes `turn_ended` with `error` for
    /// each turn still open, then `ended`. A `stopped` end closes them by
    /// itself. A turn gets at most one `turn_ended`, and none after `ended`: a
    /// prompt result that comes late is dropped.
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
        if end.reason == EndReason::AgentGone {
            tracing::warn!(
                harness = %self.harness_id,
                "structured: session ended, Claude Code is gone"
            );
        } else {
            tracing::info!(
                harness = %self.harness_id,
                code = ?end.exit_code,
                reason = ?end.reason,
                "structured: session ended"
            );
        }
        self.phase.exited(&self.harness_id, end.exit_code);
        self.state.void_dialogs(&self.harness_id);
        // The end can be seen before the prompt's failure (by the process
        // waiter, the probe or a set-option), and that failure is dropped once
        // `closed` is set.
        if end.reason != EndReason::Stopped {
            for _ in 0..std::mem::take(&mut *self.open_turns.lock()) {
                self.publish_turn_ended("error".to_owned());
            }
        }
        let reason = match end.reason {
            EndReason::Exited | EndReason::AgentGone => "exited",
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
