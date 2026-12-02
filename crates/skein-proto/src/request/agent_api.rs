//! The agent API's webview-facing commands: the bind status, the mailbox
//! summaries and the frontend's answer to a daemon-to-client request.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentApiRequest {
    /// `agent_api_status`.
    Status,
    /// `mail_unread`.
    MailUnread { room_id: String, harness_id: String },
    /// `mail_last_status_by_room`.
    MailLastStatusByRoom,
    /// `agent_request_complete`: `error` wins over `ok`; neither completes
    /// with `null`.
    RequestComplete {
        id: String,
        ok: Option<serde_json::Value>,
        error: Option<String>,
    },
}

impl AgentApiRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::MailUnread { .. } => "mailUnread",
            Self::MailLastStatusByRoom => "mailLastStatusByRoom",
            Self::RequestComplete { .. } => "requestComplete",
        }
    }
}
