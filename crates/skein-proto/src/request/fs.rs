//! Filesystem requests: the four Files commands.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FsRequest {
    /// `list_dir`.
    ListDir { path: String },
    /// `read_file_text`.
    ReadFileText { path: String },
    /// `read_image_bytes`; answers with `Reply::Bytes`.
    ReadImageBytes { path: String },
    /// `write_file_text`.
    WriteFileText {
        path: String,
        content: String,
        expected_mtime_ms: i64,
    },
    /// `fs.resolvePaths` (#991): which terminal path candidates exist on the
    /// host inside a room; a JSON array of `null` or absolute path, in order.
    ResolvePaths {
        cwd: String,
        candidates: Vec<String>,
    },
    /// `fs.pathInRoom` (#991): `null` or `path` relative to `root`, `/`-joined.
    PathInRoom { root: String, path: String },
}

impl FsRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListDir { .. } => "listDir",
            Self::ReadFileText { .. } => "readFileText",
            Self::ReadImageBytes { .. } => "readImageBytes",
            Self::WriteFileText { .. } => "writeFileText",
            Self::ResolvePaths { .. } => "resolvePaths",
            Self::PathInRoom { .. } => "pathInRoom",
        }
    }
}
