//! Workspace requests (#981): the checkouts under the daemon's optional
//! workspace root, and a folder browser confined to that root.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspacesRequest {
    /// The main checkouts under the root, as a `WorkspaceList`. With no root
    /// configured the answer is `root: null` and no entries, not an error.
    List,
    /// The sub-directories of an absolute `path` that is the root or under it,
    /// as a `WorkspaceBrowse`. Refusals: `no_workspace_root`,
    /// `outside_workspace_root`, `not_found`, `not_a_directory`.
    Browse { path: String },
}

impl WorkspacesRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Browse { .. } => "browse",
        }
    }
}
