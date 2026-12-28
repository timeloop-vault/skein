//! The one rule for what a structured harness's open prompts do to its phase
//! (#1169): it is in `permission` while a permission dialog or a question is
//! open, and is released only when neither is. The permission store and the
//! question store both move the phase through here and never see each other.
//!
//! With both open the permission dialog's tool and subagent show; a question
//! shows as the tool `AskUserQuestion`, which is what marks the phase as a
//! question (`harness_phase/stream.rs`).
//!
//! Locks: a store calls in holding its own lock; `open` is held across the
//! phase call, so the two stores' changes reach the phase in order. Nothing
//! here calls back into a store.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::harness_phase::{PermissionOpen, PhaseService};

const QUESTION_TOOL: &str = "AskUserQuestion";

/// What the phase shows for the permission store's oldest dialog.
struct Marking {
    tool_name: Option<String>,
    agent_type: Option<String>,
    agent_id: Option<String>,
}

#[derive(Default)]
struct Open {
    permission: Option<Marking>,
    question: bool,
}

pub struct DialogPhase {
    phase: Arc<PhaseService>,
    open: Mutex<HashMap<String, Open>>,
}

impl DialogPhase {
    #[must_use]
    pub fn new(phase: Arc<PhaseService>) -> Arc<Self> {
        Arc::new(Self {
            phase,
            open: Mutex::new(HashMap::new()),
        })
    }

    /// A permission dialog is open; the arguments and the result are
    /// [`PhaseService::structured_permission_opened`]'s.
    pub(super) fn permission_opened(
        &self,
        harness_id: &str,
        tool_name: Option<&str>,
        agent_type: Option<&str>,
        agent_id: Option<&str>,
        when: PermissionOpen,
    ) -> bool {
        let mut open = self.open.lock();
        open.entry(harness_id.to_owned()).or_default().permission = Some(Marking {
            tool_name: tool_name.map(str::to_owned),
            agent_type: agent_type.map(str::to_owned),
            agent_id: agent_id.map(str::to_owned),
        });
        self.phase
            .structured_permission_opened(harness_id, tool_name, agent_type, agent_id, when)
    }

    /// The last permission dialog is gone. An open question takes the phase
    /// over, so it no longer names a closed dialog.
    pub(super) fn permissions_closed(&self, harness_id: &str) {
        let mut open = self.open.lock();
        if let Some(entry) = open.get_mut(harness_id) {
            entry.permission = None;
            if entry.question {
                self.show_question(harness_id, PermissionOpen::Always);
                return;
            }
            open.remove(harness_id);
        }
        self.phase.structured_permission_closed(harness_id);
    }

    /// A question is open. While a permission dialog is too, the phase keeps
    /// the dialog's fields; it is opened with them only if it is not in
    /// `permission`.
    pub(super) fn question_opened(&self, harness_id: &str, when: PermissionOpen) {
        let mut open = self.open.lock();
        let entry = open.entry(harness_id.to_owned()).or_default();
        entry.question = true;
        match &entry.permission {
            Some(m) => {
                self.phase.structured_permission_opened(
                    harness_id,
                    m.tool_name.as_deref(),
                    m.agent_type.as_deref(),
                    m.agent_id.as_deref(),
                    PermissionOpen::IfNotOpen,
                );
            }
            None => self.show_question(harness_id, when),
        }
    }

    /// The last question is gone.
    pub(super) fn questions_closed(&self, harness_id: &str) {
        let mut open = self.open.lock();
        if let Some(entry) = open.get_mut(harness_id) {
            entry.question = false;
            if entry.permission.is_some() {
                return;
            }
            open.remove(harness_id);
        }
        self.phase.structured_permission_closed(harness_id);
    }

    fn show_question(&self, harness_id: &str, when: PermissionOpen) {
        self.phase
            .structured_permission_opened(harness_id, Some(QUESTION_TOOL), None, None, when);
    }
}
