//! Wire types of the structured Claude mode (#937): the permission dialogs and
//! the questions (#1169) a structured harness is waiting on, and how a client
//! answers them.
//!
//! `title` may carry text from the user's files: it travels only in the reply
//! to `structured.permissions` and in the `permission_request` item of the
//! `structured.attach` stream, never in the count event or a log line.
//!
//! Question text and options are agent-written and may carry text from the
//! user's files too: they travel only in the reply to `structured.questions`
//! and in the `question_request` stream item, never in the count event or a
//! log line. The same holds for the `message` of a `form_declined` item.

use serde::{Deserialize, Serialize};

use crate::harness_update::HarnessUpdate;

/// One item of a structured harness's stream (#938), tagged `kind`. `seq` is
/// per harness, strictly increasing for the daemon's lifetime and never reset
/// by a restart of the harness.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
// A wire enum built once per item; boxing the update would only churn callers.
#[allow(clippy::large_enum_variant)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StructuredStreamItem {
    /// Always the first item. `truncated`: the replay that follows lost its
    /// oldest items to the log cap.
    Attached {
        session_id: Option<String>,
        running: bool,
        truncated: bool,
    },
    /// A session started; the log was cleared.
    Started {
        seq: u64,
        session_id: String,
    },
    Update {
        seq: u64,
        update: HarnessUpdate,
    },
    /// The session ended; the stream stays open.
    Ended {
        seq: u64,
        reason: String,
    },
    /// Replay finished, what follows is live.
    Live,
}

/// The reply of `structured.attach`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructuredAttached {
    pub attach_id: u64,
}

/// One choice the agent offered in a permission dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    /// The agent's own kind string (`allow_once`, `reject_once`, ...).
    pub kind: String,
}

/// A permission dialog a structured harness is waiting on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDialog {
    /// The agent's JSON-RPC request id, echoed back as given.
    pub request_id: serde_json::Value,
    pub tool_call_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The subagent that asked (the `<id>` of its `agent-<id>.jsonl`); absent
    /// for the main session or when the subagent could not be found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub opened_at_ms: i64,
    pub options: Vec<PermissionOption>,
}

/// A client's answer to one dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PermissionAnswer {
    /// One of the dialog's offered options.
    Selected { option_id: String },
    /// Dismiss the dialog without choosing.
    Cancelled,
}

/// One choice the agent offered for a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Content to show beside the option (a mockup, a snippet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// One question of an `AskUserQuestion` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionItem {
    /// A short label for the question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub question: String,
    pub multi_select: bool,
    pub options: Vec<QuestionOption>,
}

/// The questions a structured harness is waiting on, from one tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuestion {
    /// The daemon's own id, `q_` and 32 hex characters; a client answers by
    /// it. Never reused while the daemon runs. An address, not a credential.
    pub id: String,
    pub harness_id: String,
    pub room_id: String,
    pub tool_call_id: String,
    /// The subagent that asked, as on [`PendingDialog`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub opened_at_ms: i64,
    pub questions: Vec<QuestionItem>,
}

/// The reply to one question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionReply {
    /// Labels of the chosen options.
    #[serde(default)]
    pub selected: Vec<String>,
    /// A typed answer, or a note beside the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// How a question closed. Never carries the answer itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestionOutcome {
    /// A client answered it.
    Answered,
    /// A client dismissed it.
    Declined,
    /// It closed without a client's answer: the agent withdrew it, the turn
    /// was cancelled, or the session ended or was stopped.
    Withdrawn,
}

/// A client's answer to one [`PendingQuestion`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum QuestionAnswer {
    /// One reply per question, in the order they were asked.
    Answered { answers: Vec<QuestionReply> },
    /// Dismiss the questions without answering.
    Declined,
}
