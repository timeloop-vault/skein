//! What [`super::permissions::StructuredPermissions`] needs from the outside
//! (#937), behind small traits so a test can fake the runner and the disk:
//! the structured session (its identity, answering, liveness) and the
//! subagent transcripts that tell which subagent a dialog belongs to.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use serde_json::Value;

use crate::acp::{ElicitationOutcome, PermissionOutcome};
use crate::harness_runner::HarnessRunner;

/// The event every change to a harness's pending dialogs emits:
/// `{ harnessId, roomId, pending }`. Counts only: no dialog content.
pub const STRUCTURED_PERMISSIONS_EVENT: &str = "skein://structured-permissions";

/// The same for open questions (#1169). Counts only: no question text.
pub const STRUCTURED_QUESTIONS_EVENT: &str = "skein://structured-questions";

/// Where a structured session's Claude transcript lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRef {
    pub room_id: String,
    pub session_id: String,
    pub cwd: String,
}

/// Why a permission answer was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerError {
    /// The connection says the request is no longer pending (answered
    /// meanwhile, or withdrawn by the agent): not a write failure.
    NotPending,
    /// No session, a closed connection or a failed write.
    Failed(String),
}

impl From<String> for AnswerError {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// The structured session of a harness, as the permission bookkeeping uses it.
pub trait StructuredBackend: Send + Sync {
    /// The session's room, id and cwd; `None` when the harness has none.
    fn session(&self, harness_id: &str) -> Option<SessionRef>;
    /// The session exists and has not ended.
    fn is_live(&self, harness_id: &str) -> bool;
    /// # Errors
    /// No session, the request is not pending, or the connection is closed.
    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AnswerError>;
}

impl StructuredBackend for HarnessRunner {
    fn session(&self, harness_id: &str) -> Option<SessionRef> {
        self.structured_info(harness_id).map(|i| SessionRef {
            room_id: i.room_id,
            session_id: i.session_id,
            cwd: i.cwd,
        })
    }

    fn is_live(&self, harness_id: &str) -> bool {
        self.structured_live(harness_id)
    }

    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AnswerError> {
        self.structured_answer(harness_id, request_id, outcome)
    }
}

/// The runner behind a `Weak`: the runner holds the permission sink, which
/// must not keep the runner alive in turn.
pub struct WeakRunner(pub Weak<HarnessRunner>);

impl StructuredBackend for WeakRunner {
    fn session(&self, harness_id: &str) -> Option<SessionRef> {
        self.0.upgrade()?.session(harness_id)
    }

    fn is_live(&self, harness_id: &str) -> bool {
        self.0
            .upgrade()
            .is_some_and(|r| r.structured_live(harness_id))
    }

    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AnswerError> {
        let runner = self
            .0
            .upgrade()
            .ok_or_else(|| AnswerError::Failed("the daemon is shutting down".to_owned()))?;
        StructuredBackend::answer(&*runner, harness_id, request_id, outcome)
    }
}

/// The structured session of a harness, as the question store uses it.
pub trait QuestionBackend: Send + Sync {
    /// The session exists and has not ended.
    fn is_live(&self, harness_id: &str) -> bool;
    /// # Errors
    /// No session, the request is not pending, or the connection is closed.
    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AnswerError>;
}

impl QuestionBackend for HarnessRunner {
    fn is_live(&self, harness_id: &str) -> bool {
        self.structured_live(harness_id)
    }

    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AnswerError> {
        self.structured_answer_elicitation(harness_id, request_id, outcome)
    }
}

impl QuestionBackend for WeakRunner {
    fn is_live(&self, harness_id: &str) -> bool {
        self.0
            .upgrade()
            .is_some_and(|r| r.structured_live(harness_id))
    }

    fn answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AnswerError> {
        self.0
            .upgrade()
            .ok_or_else(|| AnswerError::Failed("the daemon is shutting down".to_owned()))?
            .structured_answer_elicitation(harness_id, request_id, outcome)
    }
}

/// A subagent found for a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSubagent {
    /// The `<id>` of its `agent-<id>.jsonl`: the id the phase machine's
    /// permission correlation uses.
    pub agent_id: String,
    pub agent_type: Option<String>,
}

/// Finds the subagent an `Agent` tool use started.
pub trait SubagentLookup: Send + Sync {
    /// The subagent whose transcript's `toolUseId` is `tool_use_id`, or `None`
    /// (not delegated, not written yet, unreadable). Disk reads: call it with
    /// no lock held.
    fn find(&self, session: &SessionRef, tool_use_id: &str) -> Option<ResolvedSubagent>;
}

/// Reads `<project>/<session>/subagents/agent-<id>.meta.json` under a home
/// directory (the user's own when `None`).
pub struct DiskSubagents {
    pub home: Option<PathBuf>,
}

impl DiskSubagents {
    #[must_use]
    pub fn new(home: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self { home })
    }
}

impl SubagentLookup for DiskSubagents {
    fn find(&self, session: &SessionRef, tool_use_id: &str) -> Option<ResolvedSubagent> {
        use skein_harness::claude::{
            find_session_jsonl, read_subagent_meta, session_jsonl_path, subagent_id_from_path,
            subagents_dir,
        };
        let home = self
            .home
            .clone()
            .or_else(crate::spawn_env::state::home_dir)?;
        // The computed path first; the scan when the encoding disagrees with
        // where Claude wrote the transcript (the tail does the same).
        let computed = session_jsonl_path(&home, &session.cwd, &session.session_id);
        let dir = subagents_dir(&computed)
            .filter(|d| d.is_dir())
            .or_else(|| subagents_dir(&find_session_jsonl(&home, &session.session_id)?))?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        files.into_iter().find_map(|path| {
            let agent_id = subagent_id_from_path(&path)?;
            let meta = read_subagent_meta(&path)?;
            (meta.tool_use_id.as_deref() == Some(tool_use_id)).then_some(ResolvedSubagent {
                agent_id,
                agent_type: meta.agent_type,
            })
        })
    }
}
