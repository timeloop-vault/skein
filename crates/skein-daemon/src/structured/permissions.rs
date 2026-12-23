//! The permission dialogs of structured Claude harnesses (#937).
//!
//! In structured mode one dialog produces two signals: the ACP
//! `session/request_permission` (arriving here through
//! [`StructuredPermissionSink`]) and the #215 plugin's `PermissionRequest`
//! hook ping. This is THE signal: the hook route drops its ping for a
//! structured harness (`agent_api/phase_tap.rs`), so the phase machine hears
//! each dialog once, through [`PhaseService::structured_permission_opened`].
//!
//! Per harness, the dialogs are kept oldest first, keyed by the serialized
//! ACP request id. The phase shows the oldest pending dialog's tool and
//! subagent (`shown` says which one it was last opened with):
//!
//! - the first dialog opens `permission` ([`PermissionOpen::Always`]); a
//!   further concurrent one is only stored, and opens again
//!   ([`PermissionOpen::IfNotOpen`], with the oldest's fields) only if an
//!   inferred clear has moved the phase out of `permission` meanwhile;
//! - answering or withdrawing the dialog the phase shows, with others still
//!   pending, re-opens with the oldest remaining one, so `permission_agent_id`
//!   names a still-open dialog; removing another dialog changes no phase;
//! - removing the last one releases `permission` to `running`, never to
//!   `waiting` and never a notification.
//!
//! An inferred clear (a main `ToolUseResult`, a `UserPrompt`, the transcript
//! ending) can move the phase out of `permission` while a dialog is still
//! pending: it then reads `running` until the next dialog opens it or the set
//! empties; the dialog stays pending and in the event's count. Nothing here
//! re-asserts `permission` on its own.
//!
//! Locks: `state` is held across the phase and event calls (the phase never
//! calls back here), never across the backend's answer or the disk lookup.
//! The sink methods run on the session's reader thread and do not wait on
//! anything but those locks and a few small file reads.
//!
//! Logs: one `info` per open, answer and cancel with the harness id, the tool
//! name and whether a subagent was found; never titles, content or options.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use skein_proto::harness_update::HarnessUpdate;
use skein_proto::structured::{PendingDialog, PermissionOption};

use super::events::PendingPermission;
use super::permission_seams::{
    AnswerError, ResolvedSubagent, STRUCTURED_PERMISSIONS_EVENT, StructuredBackend, SubagentLookup,
};
use super::stream::StructuredStream;
use crate::acp::PermissionOutcome;
use crate::event_sink::{self, SharedEventSink};
use crate::harness_phase::{PermissionOpen, PhaseService};
use crate::harness_runner::StructuredPermissionSink;

/// Milliseconds since the epoch, as the phase service's clock gives them.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Why a dialog could not be answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionError {
    /// No such pending dialog (answered, withdrawn or never opened).
    UnknownRequest,
    /// The selected option is not one the dialog offered.
    InvalidOption,
    /// The session is gone.
    NotRunning,
    /// The session is up but the answer could not be sent.
    SendFailed(String),
}

impl PermissionError {
    /// The stable code a client branches on.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownRequest => "unknown_request",
            Self::InvalidOption => "invalid_option",
            Self::NotRunning => "not_running",
            Self::SendFailed(_) => "send_failed",
        }
    }
}

impl fmt::Display for PermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Self::UnknownRequest => "no such pending permission request",
            Self::InvalidOption => "that option was not offered by the request",
            Self::NotRunning => "the structured session is not running",
            Self::SendFailed(why) => why,
        };
        write!(f, "{}: {sentence}", self.code())
    }
}

/// What a client is told when a harness's dialogs change.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PermissionsChanged<'a> {
    harness_id: &'a str,
    room_id: &'a str,
    pending: usize,
}

/// What it is built from.
pub struct PermissionsDeps {
    pub phase: Arc<PhaseService>,
    pub backend: Arc<dyn StructuredBackend>,
    pub subagents: Arc<dyn SubagentLookup>,
    pub events: SharedEventSink,
    pub clock: Clock,
    /// Where a dialog opening and closing is published (#938).
    pub stream: Arc<StructuredStream>,
}

struct Dialog {
    /// The serialized request id.
    key: String,
    dialog: PendingDialog,
}

#[derive(Default)]
struct Pending {
    room_id: String,
    /// Oldest first.
    dialogs: Vec<Dialog>,
    /// The key of the dialog the phase was last opened with.
    shown: Option<String>,
}

pub struct StructuredPermissions {
    phase: Arc<PhaseService>,
    backend: Arc<dyn StructuredBackend>,
    subagents: Arc<dyn SubagentLookup>,
    events: SharedEventSink,
    clock: Clock,
    stream: Arc<StructuredStream>,
    state: Mutex<HashMap<String, Pending>>,
}

fn key_of(request_id: &Value) -> String {
    request_id.to_string()
}

impl StructuredPermissions {
    #[must_use]
    pub fn new(deps: PermissionsDeps) -> Self {
        Self {
            phase: deps.phase,
            backend: deps.backend,
            subagents: deps.subagents,
            events: deps.events,
            clock: deps.clock,
            stream: deps.stream,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// The harness's pending dialogs, oldest first.
    #[must_use]
    pub fn pending(&self, harness_id: &str) -> Vec<PendingDialog> {
        self.state
            .lock()
            .get(harness_id)
            .map(|p| p.dialogs.iter().map(|d| d.dialog.clone()).collect())
            .unwrap_or_default()
    }

    /// Answer one pending dialog. The dialog stays pending when the answer
    /// cannot be sent.
    ///
    /// # Errors
    /// [`PermissionError`].
    pub fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), PermissionError> {
        let key = key_of(request_id);
        let (tool_name, subagent) = {
            let state = self.state.lock();
            let dialog = state
                .get(harness_id)
                .and_then(|p| p.dialogs.iter().find(|d| d.key == key))
                .ok_or(PermissionError::UnknownRequest)?;
            if let PermissionOutcome::Selected(option_id) = outcome
                && !dialog
                    .dialog
                    .options
                    .iter()
                    .any(|o| &o.option_id == option_id)
            {
                return Err(PermissionError::InvalidOption);
            }
            (
                dialog.dialog.tool_name.clone(),
                dialog.dialog.agent_id.is_some(),
            )
        };
        if let Err(e) = self.backend.answer(harness_id, request_id, outcome) {
            if !self.backend.is_live(harness_id) {
                return Err(PermissionError::NotRunning);
            }
            return Err(match e {
                // Another answer or the agent's own cancel won the race: the
                // dialog no longer exists, so it goes, and the phase settles.
                AnswerError::NotPending => {
                    self.remove(harness_id, &key);
                    PermissionError::UnknownRequest
                }
                AnswerError::Failed(why) => PermissionError::SendFailed(why),
            });
        }
        tracing::info!(
            harness = %harness_id,
            tool = tool_name.as_deref(),
            subagent,
            selected = matches!(outcome, PermissionOutcome::Selected(_)),
            "structured: permission answered"
        );
        self.remove(harness_id, &key);
        Ok(())
    }

    /// Remove one dialog (answered or withdrawn) and settle the phase.
    /// Returns whether it was pending.
    fn remove(&self, harness_id: &str, key: &str) -> bool {
        let mut state = self.state.lock();
        let Some(entry) = state.get_mut(harness_id) else {
            return false;
        };
        let Some(at) = entry.dialogs.iter().position(|d| d.key == key) else {
            return false;
        };
        let gone = entry.dialogs.remove(at);
        self.resolved(harness_id, gone.dialog.request_id);
        let pending = entry.dialogs.len();
        if pending == 0 {
            self.phase.structured_permission_closed(harness_id);
            self.emit(harness_id, &entry.room_id, 0);
            state.remove(harness_id);
            return true;
        }
        if entry.shown.as_deref() == Some(key) {
            // The dialog the phase shows is gone: show the oldest left.
            self.show_oldest(harness_id, entry, PermissionOpen::Always);
        }
        self.emit(harness_id, &entry.room_id, pending);
        true
    }

    /// Tell the stream's clients a dialog is gone (once per dialog: every
    /// caller removed it from `dialogs` first, under the state lock).
    fn resolved(&self, harness_id: &str, request_id: Value) {
        self.stream
            .publish(harness_id, HarnessUpdate::PermissionResolved { request_id });
    }

    /// Open the phase with the oldest pending dialog's fields. `entry` has one.
    fn show_oldest(&self, harness_id: &str, entry: &mut Pending, when: PermissionOpen) {
        let oldest = &entry.dialogs[0];
        let opened = self.phase.structured_permission_opened(
            harness_id,
            oldest.dialog.tool_name.as_deref(),
            oldest.dialog.agent_type.as_deref(),
            oldest.dialog.agent_id.as_deref(),
            when,
        );
        if opened {
            entry.shown = Some(oldest.key.clone());
        } else if when == PermissionOpen::Always {
            entry.shown = None;
        }
    }

    fn emit(&self, harness_id: &str, room_id: &str, pending: usize) {
        let payload = PermissionsChanged {
            harness_id,
            room_id,
            pending,
        };
        if let Err(e) =
            event_sink::emit(self.events.as_ref(), STRUCTURED_PERMISSIONS_EVENT, &payload)
        {
            tracing::warn!(harness = %harness_id, error = %e, "structured: permissions event failed");
        }
    }
}

impl StructuredPermissionSink for StructuredPermissions {
    fn requested(&self, harness_id: &str, permission: PendingPermission) -> bool {
        // A request that outlives its session (a buffered one the old reader
        // thread delivers after the stop or the adapter's exit) would open a
        // dialog nothing can answer or clear: nothing is stored or opened.
        let Some(session) = self
            .backend
            .session(harness_id)
            .filter(|_| self.backend.is_live(harness_id))
        else {
            tracing::debug!(harness = %harness_id, "structured: permission request for a session that is not live; dropped");
            return false;
        };
        let subagent: Option<ResolvedSubagent> = permission
            .parent_tool_use_id
            .as_deref()
            .and_then(|tool_use_id| self.subagents.find(&session, tool_use_id));
        tracing::info!(
            harness = %harness_id,
            tool = permission.tool_name.as_deref(),
            subagent = subagent.is_some(),
            "structured: permission requested"
        );
        let dialog = Dialog {
            key: key_of(&permission.request_id),
            dialog: PendingDialog {
                request_id: permission.request_id,
                tool_call_id: permission.tool_call_id,
                title: permission.title,
                tool_name: permission.tool_name,
                agent_id: subagent.as_ref().map(|s| s.agent_id.clone()),
                agent_type: subagent.and_then(|s| s.agent_type),
                opened_at_ms: (self.clock)(),
                options: permission
                    .options
                    .into_iter()
                    .map(|(option_id, name, kind)| PermissionOption {
                        option_id,
                        name,
                        kind,
                    })
                    .collect(),
            },
        };

        let mut state = self.state.lock();
        let entry = state.entry(harness_id.to_owned()).or_default();
        if entry.room_id.is_empty() {
            entry.room_id.clone_from(&session.room_id);
        }
        if entry.dialogs.iter().any(|d| d.key == dialog.key) {
            // Still pending from the first time: it must not be cancelled.
            return true;
        }
        let first = entry.dialogs.is_empty();
        self.stream.publish(
            harness_id,
            HarnessUpdate::PermissionRequest {
                dialog: dialog.dialog.clone(),
            },
        );
        entry.dialogs.push(dialog);
        let when = if first {
            PermissionOpen::Always
        } else {
            PermissionOpen::IfNotOpen
        };
        self.show_oldest(harness_id, entry, when);
        self.emit(harness_id, &entry.room_id, entry.dialogs.len());
        true
    }

    fn cancelled(&self, harness_id: &str, request_id: &Value) {
        let key = key_of(request_id);
        let tool = self.state.lock().get(harness_id).and_then(|p| {
            p.dialogs
                .iter()
                .find(|d| d.key == key)
                .map(|d| (d.dialog.tool_name.clone(), d.dialog.agent_id.is_some()))
        });
        let Some((tool_name, subagent)) = tool else {
            return;
        };
        if self.remove(harness_id, &key) {
            tracing::info!(
                harness = %harness_id,
                tool = tool_name.as_deref(),
                subagent,
                "structured: permission withdrawn by the agent"
            );
        }
    }

    fn session_ended(&self, harness_id: &str) {
        let mut state = self.state.lock();
        let Some(entry) = state.remove(harness_id) else {
            return;
        };
        if entry.dialogs.is_empty() {
            return;
        }
        for gone in &entry.dialogs {
            self.resolved(harness_id, gone.dialog.request_id.clone());
        }
        tracing::info!(
            harness = %harness_id,
            dropped = entry.dialogs.len(),
            "structured: session ended with permission requests pending"
        );
        self.phase.structured_permission_closed(harness_id);
        self.emit(harness_id, &entry.room_id, 0);
    }
}
