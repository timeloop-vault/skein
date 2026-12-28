//! Structured-mode requests (#937): the open permission dialogs and questions
//! (#1169) of a structured Claude harness, answering one, stopping the turn,
//! the update stream and folder trust. They are not agent verbs.

use serde::{Deserialize, Serialize};

use crate::structured::{PermissionAnswer, QuestionAnswer};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StructuredRequest {
    /// The harness's pending dialogs, oldest first (a `PendingDialog` list).
    Permissions { harness_id: String },
    /// Answer one dialog; `request_id` is echoed as `permissions` gave it.
    /// Replies null, or an error `<code>: <sentence>` with the code one of
    /// `unknown_harness`, `not_structured`, `unknown_request`,
    /// `invalid_option`, `not_running`, `send_failed`.
    PermissionAnswer {
        harness_id: String,
        request_id: serde_json::Value,
        outcome: PermissionAnswer,
    },
    /// Pending questions (a `PendingQuestion` list): one harness's, oldest
    /// first, or without `harness_id` every one on the daemon, ordered by
    /// `openedAtMs` then id. A remote client's host-wide list holds only the
    /// rooms in its scope.
    Questions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        harness_id: Option<String>,
    },
    /// Answer or decline one; `question_id` is the `id` `questions` gave.
    /// Replies null, or an error `<code>: <sentence>` with the code one of
    /// `unknown_harness`, `not_structured`, `unknown_request`,
    /// `already_answered`, `invalid_answer`, `not_running`, `send_failed`.
    QuestionAnswer {
        harness_id: String,
        question_id: String,
        outcome: QuestionAnswer,
    },
    /// Ask the session to stop the current turn.
    CancelTurn { harness_id: String },
    /// Set one config option of the session (#947). Replies null.
    SetConfigOption {
        harness_id: String,
        config_id: String,
        value: String,
    },
    /// Open the harness's update stream (a `StructuredStreamItem` stream);
    /// replies `StructuredAttached`.
    Attach { harness_id: String },
    /// Close the stream an attach opened.
    Detach { harness_id: String, attach_id: u64 },
    /// Whether the harness's folder is trusted and what it brings (#1120);
    /// replies `FolderTrustReport`, or an error `<code>: <sentence>` with the
    /// code one of `unknown_harness`, `not_structured`, `folder_missing`,
    /// `store_failed`.
    FolderTrust { harness_id: String },
    /// Trust the folder and start the harness (#1120); `token` is the one the
    /// report gave. Replies null, or an error: the codes of `folderTrust`, and
    /// `changed`, `not_storable`, `start_failed`.
    FolderTrustAccept { harness_id: String, token: String },
    /// The folders of Skein's own trust record (#1134); replies
    /// `TrustedFolders`, or an error `store_failed: <sentence>`. A remote
    /// client is shown only those in its scope.
    TrustedFolders,
    /// Forget one of them (#1134); `key` is the one the list gave. Replies
    /// null, or an error `<code>: <sentence>` with the code one of
    /// `unknown_folder`, `store_failed`.
    TrustedFolderRemove { key: String },
}

impl StructuredRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Permissions { .. } => "permissions",
            Self::PermissionAnswer { .. } => "permissionAnswer",
            Self::Questions { .. } => "questions",
            Self::QuestionAnswer { .. } => "questionAnswer",
            Self::CancelTurn { .. } => "cancelTurn",
            Self::SetConfigOption { .. } => "setConfigOption",
            Self::Attach { .. } => "attach",
            Self::Detach { .. } => "detach",
            Self::FolderTrust { .. } => "folderTrust",
            Self::FolderTrustAccept { .. } => "folderTrustAccept",
            Self::TrustedFolders => "trustedFolders",
            Self::TrustedFolderRemove { .. } => "trustedFolderRemove",
        }
    }
}
