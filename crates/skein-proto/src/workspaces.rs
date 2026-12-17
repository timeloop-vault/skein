//! Replies of the `workspaces` request group (#981).

use serde::{Deserialize, Serialize};

/// One main checkout under the workspace root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntry {
    /// The checkout's absolute path.
    pub path: String,
    /// Its folder name.
    pub name: String,
    /// The branch HEAD is on; `None` when detached, unborn or unreadable.
    pub head_branch: Option<String>,
}

/// The answer to `workspaces.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceList {
    /// The canonical workspace root; `None` when the daemon has none.
    pub root: Option<String>,
    /// Main checkouts sorted by path.
    pub entries: Vec<WorkspaceEntry>,
    /// True when the scan stopped at its cap.
    pub truncated: bool,
}

/// One sub-directory in a browse answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseEntry {
    pub name: String,
    pub path: String,
}

/// The answer to `workspaces.browse`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBrowse {
    /// The canonical path that was listed.
    pub path: String,
    /// Sub-directories sorted by name.
    pub entries: Vec<BrowseEntry>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn list_reply_wire_form() {
        let list = WorkspaceList {
            root: Some("/ws".into()),
            entries: vec![WorkspaceEntry {
                path: "/ws/a".into(),
                name: "a".into(),
                head_branch: None,
            }],
            truncated: false,
        };
        let v = serde_json::to_value(&list).unwrap();
        assert_eq!(
            v,
            json!({"root": "/ws", "entries": [{"path": "/ws/a", "name": "a",
                "headBranch": null}], "truncated": false})
        );
        assert_eq!(serde_json::from_value::<WorkspaceList>(v).unwrap(), list);
        let none = WorkspaceList {
            root: None,
            entries: vec![],
            truncated: false,
        };
        assert_eq!(
            serde_json::to_value(none).unwrap(),
            json!({"root": null, "entries": [], "truncated": false})
        );
    }

    #[test]
    fn browse_reply_wire_form() {
        let b = WorkspaceBrowse {
            path: "/ws".into(),
            entries: vec![BrowseEntry {
                name: "a".into(),
                path: "/ws/a".into(),
            }],
        };
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(
            v,
            json!({"path": "/ws", "entries": [{"name": "a", "path": "/ws/a"}]})
        );
        assert_eq!(serde_json::from_value::<WorkspaceBrowse>(v).unwrap(), b);
    }
}
