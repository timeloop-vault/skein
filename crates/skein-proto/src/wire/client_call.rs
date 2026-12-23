//! Calls the daemon makes of a client (#797): the design verbs and the
//! unsaved-buffers question (answered by the webview) and a screenshot of a
//! rectangle of it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::WireError;
use super::frame::FrameKind;
use super::hello::Capability;
use super::response::{decode_response, encode_response};
use crate::peer::PeerRequest;
use crate::request::Response;

/// What a client says when it has no window to answer a call. Unavailability,
/// not a refusal: the daemon's `is_unavailable` recognises the phrase.
pub const CLIENT_NO_WINDOW: &str =
    "no webview is listening for agent requests: the app has no window";

/// What a client says when it never took the receiver of the daemon's calls.
pub const CLIENT_NOT_ANSWERING: &str = "this client does not answer calls";

/// What a client says when its handler dropped a call unanswered.
pub const CLIENT_DROPPED_CALL: &str = "the client dropped the call";

/// A rectangle of the client's webview, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CaptureRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The payload of a `ClientCall` frame. The frame's channel is the call id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "call", rename_all = "camelCase")]
// A call is built once and serialized; boxing would only complicate matching.
#[allow(clippy::large_enum_variant)]
pub enum ClientCall {
    /// A request the webview answers: a `design.*` verb or `files.dirty`.
    /// `id` is the daemon's agent-request id. Answered with a
    /// `ClientReplyJson` whose ok value is the webview's answer.
    Agent {
        id: String,
        kind: String,
        args: Value,
    },
    /// A PNG of `rect` at `scale`. Answered with a `ClientReplyBytes` holding
    /// the PNG (the daemon reads its size from the PNG header), or a
    /// `ClientReplyJson` err.
    Capture { rect: CaptureRect, scale: f64 },
    /// A request to a peer daemon over its link (#1107). Answered with a
    /// `ClientReplyJson`.
    Peer { request: PeerRequest },
}

impl ClientCall {
    /// The capability a client must have announced to be sent this call;
    /// `None` for an agent kind no capability covers.
    #[must_use]
    pub fn capability(&self) -> Option<Capability> {
        match self {
            Self::Agent { kind, .. } => agent_capability(kind),
            Self::Capture { .. } => Some(Capability::Capture),
            Self::Peer { .. } => Some(Capability::Peer),
        }
    }
}

/// The capability behind an agent request kind: `design.*` is `Design`,
/// `files.dirty` is `FilesDirty`, anything else has none. Never `Peer`:
/// only `ClientCall::Peer` reaches a peer.
#[must_use]
pub fn agent_capability(kind: &str) -> Option<Capability> {
    if kind.starts_with("design.") {
        Some(Capability::Design)
    } else if kind == "files.dirty" {
        Some(Capability::FilesDirty)
    } else {
        None
    }
}

/// The frame kind and payload that carry a client's answer to a call: the
/// response envelope of [`encode_response`] under the reply kinds.
#[must_use]
pub fn encode_client_reply(response: &Response) -> (FrameKind, Vec<u8>) {
    let (kind, payload) = encode_response(response);
    let kind = match kind {
        FrameKind::ResponseBytes => FrameKind::ClientReplyBytes,
        _ => FrameKind::ClientReplyJson,
    };
    (kind, payload)
}

/// The inverse of [`encode_client_reply`].
///
/// # Errors
/// `WrongKind` for a frame that is not a client reply; `BadJson` for a
/// malformed envelope.
pub fn decode_client_reply(kind: FrameKind, payload: &[u8]) -> Result<Response, WireError> {
    let kind = match kind {
        FrameKind::ClientReplyJson => FrameKind::ResponseJson,
        FrameKind::ClientReplyBytes => FrameKind::ResponseBytes,
        other => return Err(WireError::WrongKind(other)),
    };
    decode_response(kind, payload)
}

/// Width and height from a PNG's IHDR chunk, or `None` when the buffer is
/// not a PNG with a leading IHDR.
#[must_use]
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if png.len() < 24 || png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((width, height))
}
