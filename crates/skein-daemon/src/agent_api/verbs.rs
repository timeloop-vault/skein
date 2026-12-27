//! What an agent can actually do.
//!
//! Mostly plain functions over a [`Database`] and a [`Caller`]. Nothing
//! here knows about HTTP or MCP, which is what makes the interesting
//! properties — room scoping, the resolve prohibition, attribution —
//! testable without a server or a Tauri runtime. [`create_room`] (#330)
//! is the one exception that needs more than that: opening a room means
//! cutting a worktree and storing the room (#734, no webview round trip), so it also
//! takes an [`super::state::AgentApiState`] — itself usable with no
//! Tauri runtime via `AgentApiState::for_test`, so the "no server
//! needed" property still holds in tests.
//!
//! Two rules run through all of them:
//!
//! * **The caller's room is the only room.** Every verb that names a
//!   thread re-reads that thread and compares its `room_id`. A thread
//!   id guessed from another room is [`VerbError::NotFound`], not a
//!   silent read of someone else's review.
//! * **Anchoring is not reimplemented here.** Where a comment sits
//!   *now* comes from [`crate::review_surface::query::file_impl`], the
//!   same call the pane makes, so the agent and the user are never
//!   looking at two different answers to the same question.
//!
//! # Where things are
//!
//! | File | The question it answers |
//! |---|---|
//! | `verbs/review.rs` | What the reviewer said, what the diff under review is, and has it been signed off. |
//! | `verbs/review_ctx.rs` | How a thread is looked up in the caller's room, and the per-room reads a comment listing needs. |
//! | `verbs/find_rooms.rs` | Which rooms own, contain or sit under a path (#354). |
//! | `verbs/mail.rs` | How a harness sends, reads and pages back through mail (#327, #364). |
//! | `verbs/mail_send.rs` | `send_message`'s entry: a local send, or one to a linked daemon (#1111). |
//! | `verbs/mail_routing.rs` | Where mail goes: recipient resolution, refusals, and recording and emitting a send. |
//! | `verbs/room_create.rs` | How an agent opens a whole new room (#330). |
//! | `verbs/room_close.rs` | How an agent archives a room it created (#411). |
//! | `verbs/harness_control.rs` | How an agent opens or closes a harness in a room (#411). |
//! | `verbs/design.rs` | How an agent reads and drives a room's design pane (#512). |
//! | `verbs/design_ask.rs` | Asking the clients for a design verb (#797). |
//! | `verbs/design_changes.rs` | `show_changes`: outline the elements a diff scope touches (#547). |
//! | `verbs/design_screenshot.rs` | `get_design_screenshot` and `show_design_pane`: see the preview, make it visible (#552). |
//! | `verbs/list_rooms.rs` | `list_rooms`: filtered, ordered, paged room listing (#356, #612). |
//! | `verbs/peer_listing.rs` | What the listings share about linked daemons (#1113). |
//! | `verbs/room_listing.rs` | The cross-room reads: one room, a room's harnesses, the phase round trip (#356). |
//! | `verbs/context_status.rs` | `context_status`: the caller's own context size against the user's limit (#689). |
//! | `verbs/info.rs` | Which Skein build the agent runs under (#535). |
//! | `verbs/shared.rs` | Constants and helpers more than one family uses. |
//!
//! This file keeps [`VerbError`] and re-exports every verb, argument
//! and result type, so callers keep writing `verbs::X`.

mod close_apply;
mod context_status;
mod design;
mod design_ask;
mod design_changes;
mod design_screenshot;
mod find_rooms;
mod harness_build;
mod harness_control;
mod info;
mod list_rooms;
mod mail;
mod mail_history;
mod mail_routing;
mod mail_send;
mod peer_listing;
mod review;
mod review_ctx;
mod room_close;
mod room_create;
mod room_listing;
mod room_naming;
mod shared;

pub use context_status::*;
pub use design::*;
pub use design_changes::*;
pub use design_screenshot::*;
pub use find_rooms::*;
pub use harness_control::*;
pub use info::*;
pub use list_rooms::*;
pub use mail::*;
pub use mail_history::*;
pub use mail_send::*;
pub(crate) use peer_listing::PEER_DEADLINE;
pub use peer_listing::{DaemonRef, DaemonState, DaemonStatus};
pub use review::*;
pub use room_close::*;
pub use room_create::*;
pub use room_listing::*;

// What the listings a linked daemon asks for share with the local ones
// (`peer_rooms`).
pub(crate) use find_rooms::match_rooms;
pub(crate) use list_rooms::{lead_ids, lifecycle_of, visible_ordered};
pub(crate) use room_listing::{KNOWN_PHASES, RoomMiss, harness_snapshots, open_room};

// What a linked daemon's mail shares with a local send (`peer_mail`).
pub(crate) use mail_routing::{
    MailParties, TargetRefusal, find_mail_target, mail_action_payload, mail_lead_harness,
    record_and_emit,
};
pub(crate) use shared::{MAX_MESSAGE_BYTES, MAX_UNREAD_MESSAGES, SEND_RATE};

/// Why a verb refused. The HTTP and MCP layers each map these into
/// their own vocabulary; the verbs themselves only say what went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerbError {
    /// No such thread *in this room* — the two cases are deliberately
    /// indistinguishable to the caller, so a token cannot be used to
    /// probe another room for thread ids.
    NotFound(String),
    /// The request was understood and refused.
    Refused(String),
    /// The room has no worktree, or git could not answer.
    Unavailable(String),
    /// Something below us failed.
    Internal(String),
}

impl VerbError {
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m) | Self::Refused(m) | Self::Unavailable(m) | Self::Internal(m) => m,
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::NotFound(_) => 404,
            Self::Refused(_) => 403,
            Self::Unavailable(_) => 409,
            Self::Internal(_) => 500,
        }
    }
}

type VerbResult<T> = Result<T, VerbError>;

pub(super) fn internal(e: impl std::fmt::Display) -> VerbError {
    VerbError::Internal(e.to_string())
}
