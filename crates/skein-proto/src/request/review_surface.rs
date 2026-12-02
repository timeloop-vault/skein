//! Review-surface requests: the fifteen review pane commands.
//!
//! `scope`, `thread` and `seen` are daemon types (`Scope`, `NewThread`,
//! `SeenInput`), so they travel as JSON values and the dispatcher decodes them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ReviewSurfaceRequest {
    /// `review_scope`; `scope` absent means the branch scope.
    Scope {
        room_id: String,
        cwd: String,
        scope: Option<Value>,
        commit_sha: Option<String>,
    },
    /// `review_file`.
    File {
        room_id: String,
        cwd: String,
        path: String,
        scope: Option<Value>,
        commit_sha: Option<String>,
    },
    /// `review_image_bytes`; answers with `Reply::Bytes`.
    ImageBytes {
        room_id: String,
        cwd: String,
        path: String,
        scope: Value,
        commit_sha: Option<String>,
        side: String,
    },
    /// `review_add_thread`.
    AddThread {
        room_id: String,
        cwd: String,
        thread: Value,
    },
    /// `review_element_seen`.
    ElementSeen {
        room_id: String,
        thread_id: String,
        seen: Value,
    },
    /// `review_element_threads`.
    ElementThreads { room_id: String, entry: String },
    /// `review_reply`.
    Reply {
        room_id: String,
        thread_id: String,
        body: String,
    },
    /// `review_edit_comment`.
    EditComment { comment_id: String, body: String },
    /// `review_delete_comment`.
    DeleteComment { comment_id: String },
    /// `review_delete_thread`.
    DeleteThread { thread_id: String },
    /// `review_resolve_thread`.
    ResolveThread { thread_id: String, resolved: bool },
    /// `review_mark_viewed`.
    MarkViewed {
        room_id: String,
        path: String,
        content_hash: String,
        viewed: bool,
    },
    /// `review_set_base`.
    SetBase {
        room_id: String,
        cwd: String,
        base_ref: String,
    },
    /// `review_signoff_status`.
    SignoffStatus { room_id: String, cwd: String },
    /// `review_set_signoff`.
    SetSignoff {
        room_id: String,
        cwd: String,
        approved: bool,
        note: Option<String>,
    },
}

impl ReviewSurfaceRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Scope { .. } => "scope",
            Self::File { .. } => "file",
            Self::ImageBytes { .. } => "imageBytes",
            Self::AddThread { .. } => "addThread",
            Self::ElementSeen { .. } => "elementSeen",
            Self::ElementThreads { .. } => "elementThreads",
            Self::Reply { .. } => "reply",
            Self::EditComment { .. } => "editComment",
            Self::DeleteComment { .. } => "deleteComment",
            Self::DeleteThread { .. } => "deleteThread",
            Self::ResolveThread { .. } => "resolveThread",
            Self::MarkViewed { .. } => "markViewed",
            Self::SetBase { .. } => "setBase",
            Self::SignoffStatus { .. } => "signoffStatus",
            Self::SetSignoff { .. } => "setSignoff",
        }
    }
}
