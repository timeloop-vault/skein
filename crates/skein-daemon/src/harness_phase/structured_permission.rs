//! The phase service's entry points for a structured harness's ACP
//! permission dialogs (#937). The ACP `session/request_permission` is the
//! one signal; the plugin's `PermissionRequest` hook ping for the same dialog
//! is dropped before it gets here (`agent_api/phase_tap.rs`), so the machine
//! hears each dialog once. The bookkeeping of which dialogs are open lives in
//! `structured::permissions`; these two calls only move the phase.

use super::service::PhaseService;
use super::types::{ActivityPhase, TransitionSource};

/// When to open `permission` for a dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionOpen {
    /// Open it, and overwrite the tool and subagent fields if it is open
    /// already (`set_permission_from_adapter` is not idempotent).
    Always,
    /// Open it only if the harness is not in `permission` now: a further
    /// concurrent dialog must not overwrite what the phase shows, but an
    /// inferred clear (a transcript row, a keystroke) may have moved the
    /// phase on while a dialog was still pending.
    IfNotOpen,
}

impl PhaseService {
    /// Move the harness to `permission` for an ACP dialog; `agent_id` is the
    /// `<id>` of the subagent's `agent-<id>.jsonl` (what `clear_permission`
    /// correlates on), `None` for the main session. Returns whether the
    /// phase was set by this call: false for an unknown or exited harness,
    /// and for [`PermissionOpen::IfNotOpen`] when it was in `permission`.
    pub fn structured_permission_opened(
        &self,
        id: &str,
        tool_name: Option<&str>,
        agent_type: Option<&str>,
        agent_id: Option<&str>,
        when: PermissionOpen,
    ) -> bool {
        self.with_for(id, |s, now| {
            match s.machine.get(id).map(|a| a.phase) {
                None | Some(ActivityPhase::Exited) => return false,
                Some(ActivityPhase::Permission) if when == PermissionOpen::IfNotOpen => {
                    return false;
                }
                Some(_) => {}
            }
            s.machine.set_permission_from_adapter(
                id,
                TransitionSource::AcpPermission,
                tool_name,
                agent_type,
                agent_id,
                now,
            );
            true
        })
    }

    /// No ACP dialog is pending any more: leave `permission` for `running`
    /// (`release_permission`), and touch no other phase. Never `waiting`, never
    /// a notification: whether the turn is over is the transcript's to say.
    pub fn structured_permission_closed(&self, id: &str) {
        self.with_for(id, |s, now| {
            s.machine
                .release_permission(id, TransitionSource::AcpPermissionResolved, now);
        });
    }
}
