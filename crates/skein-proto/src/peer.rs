//! What one daemon may ask of another over a link (#1107): [`PeerRequest`]
//! and its replies.
//!
//! The replies are their own types, not the local ones: none ever carries a
//! sign-off, a session id, a last status or a url. A daemon that shows a
//! peer's rooms builds any link itself.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The harness a [`PeerRequest`] acts for. The ids are bare: the receiver
/// takes the daemon from the authenticated link, never from the payload. The
/// names are display text only, never used for a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeerCaller {
    pub room_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_name: Option<String>,
}

/// Everything that can be asked over a link; anything else does not exist on
/// it. Unknown fields are refused: both ends speak the exact same version.
/// `Debug` leaves out mail bodies and prompts.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PeerRequest {
    /// Stores a message for a room or harness of the receiver; `to` is its
    /// bare id.
    MailDeliver {
        message_id: String,
        from: PeerCaller,
        to: String,
        body: String,
        /// Epoch ms on the sender's clock.
        sent_ms: i64,
    },
    /// Every room; the asking daemon filters and pages itself. Braced, because
    /// serde ignores unknown fields on a unit variant.
    ListRooms {},
    GetRoom {
        room_id: String,
    },
    ListHarnesses {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room_id: Option<String>,
    },
    FindRoomsForPath {
        path: String,
    },
    CreateRoom {
        caller: PeerCaller,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch_mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_branch: Option<String>,
        task: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    CloseRoom {
        caller: PeerCaller,
        room_id: String,
    },
    OpenHarness {
        caller: PeerCaller,
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    CloseHarness {
        caller: PeerCaller,
        harness_id: String,
    },
}

impl PeerRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::MailDeliver { .. } => "mailDeliver",
            Self::ListRooms {} => "listRooms",
            Self::GetRoom { .. } => "getRoom",
            Self::ListHarnesses { .. } => "listHarnesses",
            Self::FindRoomsForPath { .. } => "findRoomsForPath",
            Self::CreateRoom { .. } => "createRoom",
            Self::CloseRoom { .. } => "closeRoom",
            Self::OpenHarness { .. } => "openHarness",
            Self::CloseHarness { .. } => "closeHarness",
        }
    }
}

impl fmt::Debug for PeerRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HIDDEN: &str = "<redacted>";
        let mut d = f.debug_struct(self.name());
        match self {
            Self::MailDeliver {
                message_id,
                from,
                to,
                body: _,
                sent_ms,
            } => d
                .field("message_id", message_id)
                .field("from", from)
                .field("to", to)
                .field("body", &HIDDEN)
                .field("sent_ms", sent_ms),
            Self::ListRooms {} => &mut d,
            Self::GetRoom { room_id } => d.field("room_id", room_id),
            Self::ListHarnesses { room_id } => d.field("room_id", room_id),
            Self::FindRoomsForPath { path } => d.field("path", path),
            Self::CreateRoom {
                caller,
                path,
                branch_mode,
                branch,
                base_branch,
                task,
                kind,
                agent,
                prompt,
            } => d
                .field("caller", caller)
                .field("path", path)
                .field("branch_mode", branch_mode)
                .field("branch", branch)
                .field("base_branch", base_branch)
                .field("task", task)
                .field("kind", kind)
                .field("agent", agent)
                .field("prompt", &prompt.as_ref().map(|_| HIDDEN)),
            Self::CloseRoom { caller, room_id } => {
                d.field("caller", caller).field("room_id", room_id)
            }
            Self::OpenHarness {
                caller,
                room_id,
                kind,
                agent,
                prompt,
            } => d
                .field("caller", caller)
                .field("room_id", room_id)
                .field("kind", kind)
                .field("agent", agent)
                .field("prompt", &prompt.as_ref().map(|_| HIDDEN)),
            Self::CloseHarness { caller, harness_id } => {
                d.field("caller", caller).field("harness_id", harness_id)
            }
        }
        .finish()
    }
}

/// Who did something, as the answering daemon records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerAttribution {
    /// Absent = the answering daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_id: Option<String>,
    pub room_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_id: Option<String>,
}

/// The answer to `mailDeliver`: where the message went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerMailDelivered {
    pub room_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    pub harness_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_name: Option<String>,
}

/// One room of `listRooms`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRoomSummary {
    pub room_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub archived: bool,
    pub retired: bool,
    pub harness_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<PeerAttribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_harness_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_first_line: Option<String>,
    pub lifecycle: String,
}

/// The answer to `listRooms`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRoomList {
    pub rooms: Vec<PeerRoomSummary>,
    pub has_more: bool,
    pub unreadable_rooms: u32,
}

/// One harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerHarness {
    pub room_id: String,
    pub room_name: String,
    pub harness_id: String,
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outstanding_subagents: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outstanding_background_tasks: Option<u32>,
}

/// The answer to `listHarnesses`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerHarnessList {
    pub harnesses: Vec<PeerHarness>,
    pub has_more: bool,
}

/// The answer to `getRoom`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRoomDetail {
    pub room_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<PeerAttribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_first_line: Option<String>,
    pub harnesses: Vec<PeerHarness>,
}

/// One room of `findRoomsForPath`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
// The flags are independent facts about the room, as in the local reply.
#[allow(clippy::struct_excessive_bools)]
pub struct PeerPathMatch {
    pub room_id: String,
    pub name: String,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub archived: bool,
    pub safe_to_remove: bool,
    pub retired: bool,
    pub repo_mismatch: bool,
    /// How the room's folder relates to the asked path.
    #[serde(rename = "match")]
    pub match_kind: String,
}

/// The answer to `findRoomsForPath`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerPathMatches {
    pub rooms: Vec<PeerPathMatch>,
    /// True = rows were dropped, so the absence of a match is not permission
    /// to remove a folder.
    pub has_more: bool,
    pub unreadable_rooms: u32,
}

/// The answer to `createRoom`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRoomCreated {
    pub room_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub harness_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_behind_upstream: Option<u32>,
}

/// The answer to `closeRoom`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRoomClosed {
    pub room_id: String,
    /// Epoch ms.
    pub archived: i64,
    pub closed_by: PeerAttribution,
}

/// The answer to `openHarness`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerHarnessOpened {
    pub room_id: String,
    pub harness_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// The answer to `closeHarness`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerHarnessClosed {
    pub room_id: String,
    pub harness_id: String,
    /// The phase the close interrupted.
    pub phase: String,
    pub closed_by: PeerAttribution,
}

#[cfg(test)]
mod tests;
