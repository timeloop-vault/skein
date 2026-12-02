//! Git requests: the twelve `git_*` commands.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GitRequest {
    /// `git_is_repo`.
    IsRepo { path: String },
    /// `git_inspect_folder`.
    InspectFolder { path: String },
    /// `git_repo_identity`.
    RepoIdentity { path: String },
    /// `git_head_branch`.
    HeadBranch { path: String },
    /// `git_propose_worktree_path`.
    ProposeWorktreePath {
        repo_path: String,
        task_slug: String,
    },
    /// `git_add_worktree`.
    AddWorktree {
        repo_path: String,
        branch: String,
        base_branch: String,
        worktree_path: String,
    },
    /// `git_restore_worktree`.
    RestoreWorktree {
        repo_path: String,
        branch: String,
        worktree_path: String,
    },
    /// `git_status`.
    Status { path: String },
    /// `git_watch_start`; takes a unit stream.
    WatchStart {
        path: String,
        skip_ignored: Option<bool>,
    },
    /// `git_head_watch_start`; takes a unit stream.
    HeadWatchStart { path: String },
    /// `git_watch_stop`.
    WatchStop { id: String },
    /// `git_diff`.
    Diff { path: String },
}

impl GitRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::IsRepo { .. } => "isRepo",
            Self::InspectFolder { .. } => "inspectFolder",
            Self::RepoIdentity { .. } => "repoIdentity",
            Self::HeadBranch { .. } => "headBranch",
            Self::ProposeWorktreePath { .. } => "proposeWorktreePath",
            Self::AddWorktree { .. } => "addWorktree",
            Self::RestoreWorktree { .. } => "restoreWorktree",
            Self::Status { .. } => "status",
            Self::WatchStart { .. } => "watchStart",
            Self::HeadWatchStart { .. } => "headWatchStart",
            Self::WatchStop { .. } => "watchStop",
            Self::Diff { .. } => "diff",
        }
    }
}
