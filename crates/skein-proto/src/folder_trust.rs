//! Wire types of the folder-trust card (#1120): what a folder's files would
//! make a structured Claude session run.
//!
//! Item texts come from the user's (possibly hostile) files: they travel only
//! in the report, never in a log line.

use serde::{Deserialize, Serialize};

/// Whether the folder may be started without asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderTrustState {
    Trusted,
    Untrusted,
    /// A trust record could not be read, so it cannot be told.
    Unreadable,
}

/// What an item of the card is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BringsKind {
    Hooks,
    McpServers,
    /// Commands Claude runs for credentials, status lines and the like.
    Helpers,
    /// Environment variables, by name only.
    Env,
    PreApproved,
    Plugins,
    Other,
}

/// One thing the folder brings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BringsItem {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The file it was found in.
    pub source: String,
}

/// The items of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BringsGroup {
    pub kind: BringsKind,
    /// How many were found; `items` may hold fewer.
    pub total: u32,
    pub items: Vec<BringsItem>,
}

/// Everything the trust card shows about one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderTrustReport {
    pub state: FolderTrustState,
    /// `"claude"` or `"skein"`: whose record says trusted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_by: Option<String>,
    /// The folder a yes would trust.
    pub folder: String,
    pub covers_worktrees: bool,
    /// Why the state is `unreadable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub brings: Vec<BringsGroup>,
    /// Files that exist but could not be inspected.
    pub uninspected: Vec<String>,
    /// Names the state of the files shown, so a later yes can be checked
    /// against it.
    pub token: String,
}

/// One folder of Skein's own trust record (#1134).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedFolder {
    /// Names the row in a removal; opaque to the client.
    pub key: String,
    /// The folder, cleaned for display.
    pub folder: String,
    pub trusted_at_ms: i64,
    /// `"local"` or `"remote"`: which kind of client answered.
    pub origin: String,
}

/// The reply of `trustedFolders` (#1134).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedFolders {
    /// Oldest first.
    pub folders: Vec<TrustedFolder>,
    /// Folders left out because they are outside what the client may reach.
    pub hidden: u32,
}

#[cfg(test)]
#[path = "folder_trust_tests.rs"]
mod tests;
