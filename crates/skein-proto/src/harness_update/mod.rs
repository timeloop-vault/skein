//! The normalized "what a harness did" type (#939), named after the variants
//! of ACP's `session/update`.
//!
//! Today only the structured (ACP) claude mode (#937) produces it; the
//! `JSONL` and `SSE` extractors are not moved onto it yet. Phase is NOT part of
//! it: the daemon's phase machine stays the one authority for that. All JSON
//! field names are `camelCase`; enum tag values are `snake_case`, spelled as ACP
//! spells them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::structured::{PendingDialog, PendingQuestion, QuestionOutcome};

mod config;
mod content;
#[cfg(test)]
mod tests;

pub use config::{ConfigOption, ConfigOptionValue};
pub use content::{
    AvailableCommand, ContentBlock, Cost, PlanEntry, PlanPriority, PlanStatus, ToolCallContent,
    ToolCallLocation, ToolCallStatus, ToolKind,
};

/// A chunk of a message (user, agent or agent thought).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageChunk {
    pub content: ContentBlock,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The tool call (a subagent's `Agent` call) this chunk belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
}

/// A tool call as first announced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool_call_id: String,
    pub title: String,
    /// The tool's own name (`Bash`, `Edit`, ...), when the producer knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: ToolKind,
    #[serde(default)]
    pub status: ToolCallStatus,
    #[serde(default)]
    pub content: Vec<ToolCallContent>,
    #[serde(default)]
    pub locations: Vec<ToolCallLocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// The producer's raw per-kind `_meta` object, unnormalized. For claude:
    /// `claudeCode.toolName`, `toolResponse` and the terminal keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

/// A change to a tool call: an absent field is unchanged. `content` and
/// `locations`, when present, replace the earlier value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallUpdate {
    pub tool_call_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ToolKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolCallStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolCallContent>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<ToolCallLocation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// Per-kind and unnormalized, as on [`ToolCall`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

/// One thing a harness did, tagged `sessionUpdate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "sessionUpdate",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum HarnessUpdate {
    UserMessageChunk(MessageChunk),
    AgentMessageChunk(MessageChunk),
    AgentThoughtChunk(MessageChunk),
    ToolCall(ToolCall),
    ToolCallUpdate(ToolCallUpdate),
    Plan {
        entries: Vec<PlanEntry>,
    },
    AvailableCommandsUpdate {
        available_commands: Vec<AvailableCommand>,
    },
    CurrentModeUpdate {
        current_mode_id: String,
    },
    UsageUpdate {
        used: u64,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<Cost>,
    },
    /// Skein's own, not an ACP session update: the turn ended. `stop_reason`
    /// is the `session/prompt` response's (`end_turn`, `max_tokens`,
    /// `max_turn_requests`, `refusal`, `cancelled`), kept as a string; the
    /// producer uses `error` when the prompt failed.
    TurnEnded {
        stop_reason: String,
    },
    /// Skein's own: a permission dialog opened.
    PermissionRequest {
        dialog: PendingDialog,
    },
    /// Skein's own: the dialog with this JSON-RPC request id is gone.
    PermissionResolved {
        request_id: Value,
    },
    /// Skein's own: the agent asked the user questions (#1169).
    QuestionRequest {
        question: PendingQuestion,
    },
    /// Skein's own: the question with this [`PendingQuestion::id`] is gone.
    QuestionResolved {
        id: String,
        outcome: QuestionOutcome,
    },
    /// Skein's own: a form request that is not a question was cancelled by
    /// Skein; `message` is the request's own message text.
    FormDeclined {
        message: String,
    },
    /// The session's config options, the full list (#947).
    ConfigOptionUpdate {
        config_options: Vec<ConfigOption>,
    },
    /// An ACP update Skein does not model yet (`plan_update`,
    /// `session_info_update`, ...), kept raw so nothing is dropped.
    Unknown {
        tag: String,
        raw: Value,
    },
}
