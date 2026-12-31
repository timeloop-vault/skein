//! Streams and the event subscription on the wire (#796): which requests
//! open a stream, the `Subscribe` message, the stream item payload and the
//! codecs that are the only way a stream item crosses the socket.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::error::WireError;
use super::frame::FrameKind;
use crate::request::{
    DesignRequest, GitRequest, HarnessEventsRequest, Request, RunnerRequest, StructuredRequest,
};
use crate::streams::PtyEvent;

/// What a stream's items are. The sink behind a stream is typed, so both
/// ends of the socket must agree on the item type from the request alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    /// Items are `()`, a bare tick (JSON `null`).
    Unit,
    /// Items are [`PtyEvent`]; `Data` travels as raw bytes.
    Pty,
    /// Items are `ClaudeEvent`, as JSON.
    Claude,
    /// Items are `OpencodeEvent`, as JSON.
    Opencode,
    /// Items are `StructuredStreamItem`, as JSON.
    Structured,
}

impl Request {
    /// The stream this request opens, if it opens one. Both a `Request` and
    /// a `RequestNow` frame open it, on the request's own channel. The four
    /// streaming groups are matched variant by variant and the rest are named
    /// group by group, on purpose: a new variant or group forces a decision
    /// here.
    #[must_use]
    pub fn stream_kind(&self) -> Option<StreamKind> {
        match self {
            Self::Runner(r) => match r {
                RunnerRequest::EnsureRunning { .. } => Some(StreamKind::Pty),
                RunnerRequest::Stop { .. }
                | RunnerRequest::SessionReport { .. }
                | RunnerRequest::Detach { .. } => None,
            },
            Self::HarnessEvents(r) => match r {
                HarnessEventsRequest::ClaudeAttach { .. } => Some(StreamKind::Claude),
                HarnessEventsRequest::OpencodeAttach { .. } => Some(StreamKind::Opencode),
                HarnessEventsRequest::ClaudeDetach { .. }
                | HarnessEventsRequest::ClaudeReattach { .. }
                | HarnessEventsRequest::OpencodeDetach { .. } => None,
            },
            Self::Git(r) => match r {
                GitRequest::WatchStart { .. } | GitRequest::HeadWatchStart { .. } => {
                    Some(StreamKind::Unit)
                }
                GitRequest::IsRepo { .. }
                | GitRequest::InspectFolder { .. }
                | GitRequest::RepoIdentity { .. }
                | GitRequest::HeadBranch { .. }
                | GitRequest::ProposeWorktreePath { .. }
                | GitRequest::AddWorktree { .. }
                | GitRequest::RestoreWorktree { .. }
                | GitRequest::Status { .. }
                | GitRequest::WatchStop { .. }
                | GitRequest::Diff { .. } => None,
            },
            Self::Design(r) => match r {
                DesignRequest::WatchStart { .. } => Some(StreamKind::Unit),
                DesignRequest::PreviewBase { .. }
                | DesignRequest::ListEntries { .. }
                | DesignRequest::Fetch { .. } => None,
            },
            Self::Structured(r) => match r {
                StructuredRequest::Attach { .. } => Some(StreamKind::Structured),
                StructuredRequest::Permissions { .. }
                | StructuredRequest::PermissionAnswer { .. }
                | StructuredRequest::Questions { .. }
                | StructuredRequest::QuestionAnswer { .. }
                | StructuredRequest::CancelTurn { .. }
                | StructuredRequest::SetConfigOption { .. }
                | StructuredRequest::Detach { .. }
                | StructuredRequest::FolderTrust { .. }
                | StructuredRequest::FolderTrustAccept { .. }
                | StructuredRequest::TrustedFolders
                | StructuredRequest::TrustedFolderRemove { .. } => None,
            },
            Self::Rooms(_)
            | Self::Fs(_)
            | Self::SpawnEnv(_)
            | Self::Resume(_)
            | Self::HermesProfile(_)
            | Self::HarnessArgv(_)
            | Self::ReviewSurface(_)
            | Self::Review(_)
            | Self::Phase(_)
            | Self::Delivery(_)
            | Self::Pty(_)
            | Self::HermesActions(_)
            | Self::HarnessLog(_)
            | Self::Todos(_)
            | Self::Daemon(_)
            | Self::PlanUsage(_)
            | Self::Workspaces(_)
            | Self::Devices(_)
            | Self::Accept(_)
            | Self::Telemetry(_)
            | Self::Peers(_)
            | Self::Peer(_)
            | Self::AgentApi(_) => None,
        }
    }
}

/// The payload of a `Subscribe` frame: replay the event log after `since`
/// if the daemon instance matches, then stream live events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscribe {
    pub instance_id: String,
    pub since: u64,
}

/// The payload of a `StreamJson` or `StreamBytes` frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamItem {
    Json(Vec<u8>),
    Bytes(Vec<u8>),
}

impl StreamItem {
    /// The frame kind that carries this item.
    #[must_use]
    pub fn kind(&self) -> FrameKind {
        match self {
            Self::Json(_) => FrameKind::StreamJson,
            Self::Bytes(_) => FrameKind::StreamBytes,
        }
    }

    /// The frame payload.
    #[must_use]
    pub fn into_payload(self) -> Vec<u8> {
        match self {
            Self::Json(b) | Self::Bytes(b) => b,
        }
    }

    /// The inverse of [`kind`](Self::kind) plus [`into_payload`](Self::into_payload).
    ///
    /// # Errors
    /// `WrongKind` when the frame is not a stream item.
    pub fn from_frame(kind: FrameKind, payload: Vec<u8>) -> Result<Self, WireError> {
        match kind {
            FrameKind::StreamJson => Ok(Self::Json(payload)),
            FrameKind::StreamBytes => Ok(Self::Bytes(payload)),
            other => Err(WireError::WrongKind(other)),
        }
    }
}

/// A PTY item for the wire: output is raw bytes, the rest is JSON.
#[must_use]
pub fn encode_pty_event(event: &PtyEvent) -> StreamItem {
    match event {
        PtyEvent::Data { chunk } => StreamItem::Bytes(chunk.clone().into_bytes()),
        // Serializing these plain fields cannot fail.
        other => StreamItem::Json(serde_json::to_vec(other).unwrap_or_default()),
    }
}

/// The inverse of [`encode_pty_event`]. A JSON item that is a `Data` event
/// is accepted too.
///
/// # Errors
/// `BadUtf8` for a `Bytes` item that is not UTF-8; `BadJson` for a bad JSON
/// item.
pub fn decode_pty_event(item: StreamItem) -> Result<PtyEvent, WireError> {
    match item {
        StreamItem::Bytes(b) => String::from_utf8(b)
            .map(|chunk| PtyEvent::Data { chunk })
            .map_err(|_| WireError::BadUtf8),
        StreamItem::Json(b) => Ok(serde_json::from_slice(&b)?),
    }
}

/// A JSON stream item (`()` is `null`, plus the Claude and opencode events).
///
/// # Errors
/// `BadJson` when `value` does not serialize.
pub fn encode_json_item<T: Serialize>(value: &T) -> Result<StreamItem, WireError> {
    Ok(StreamItem::Json(serde_json::to_vec(value)?))
}

/// The inverse of [`encode_json_item`].
///
/// # Errors
/// `UnexpectedBytes` for a `Bytes` item; `BadJson` for bad JSON.
pub fn decode_json_item<T: DeserializeOwned>(item: StreamItem) -> Result<T, WireError> {
    match item {
        StreamItem::Json(b) => Ok(serde_json::from_slice(&b)?),
        StreamItem::Bytes(_) => Err(WireError::UnexpectedBytes),
    }
}
