//! Wire types of the structured Claude mode (#937): the permission dialogs a
//! structured harness is waiting on and how a client answers one.
//!
//! `title` may carry text from the user's files: it travels only in the reply
//! to `structured.permissions`, never in an event or a log line.

use serde::{Deserialize, Serialize};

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
