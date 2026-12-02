//! The client-to-daemon request set (#794): one [`Request`] variant per
//! command group, one enum per group in its own file. A group is added with
//! a file here, a dispatch module in `skein-daemon` and one match arm.
//!
//! Field rule: a type already in this crate or std is used as is; any other
//! (a daemon-crate type) travels as `serde_json::Value` and the dispatcher
//! deserializes it. DTOs are not moved here for that.
//!
//! Wire shape: `{"group":"rooms","request":{"type":"load"}}`.

use serde::{Deserialize, Serialize};

pub mod fs;
pub mod git;
pub mod rooms;

pub use fs::FsRequest;
pub use git::GitRequest;
pub use rooms::RoomsRequest;

/// One call from a client to the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "group", content = "request", rename_all = "camelCase")]
pub enum Request {
    Rooms(RoomsRequest),
    Git(GitRequest),
    Fs(FsRequest),
}

impl Request {
    /// The group and command, for error messages: `rooms.load`.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Rooms(r) => format!("rooms.{}", r.name()),
            Self::Git(r) => format!("git.{}", r.name()),
            Self::Fs(r) => format!("fs.{}", r.name()),
        }
    }
}

/// What a request answers with on success.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Json(serde_json::Value),
    /// Raw bytes, for the commands that return an image.
    Bytes(Vec<u8>),
}

/// A request's outcome; the error is the command's own message.
pub type Response = Result<Reply, String>;

#[cfg(test)]
mod tests;
