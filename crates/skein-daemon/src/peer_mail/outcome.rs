//! What one delivery attempt came to (docs/skeind-p3b-design.md,
//! "Store-and-forward mail", the Transient/Final table). Only the codes in
//! [`FINAL_CODES`] end a message: anything else is retried, so an unknown
//! answer never loses mail.

use skein_proto::peer::PeerMailDelivered;
use skein_proto::{Reply, Response};

use super::notice::UNLINKED;
use crate::client_router::CallError;
use crate::devices::clean_label;
use crate::peer_ids::{is_harness_id, is_room_id};
use crate::peer_link::PeerCallError;

#[cfg(test)]
mod tests;

/// The refusals that retrying cannot fix.
pub const FINAL_CODES: [&str; 8] = [
    "not_found",
    "archived",
    "cannot_read_mail",
    "mail_disabled",
    "duplicate_id",
    "invalid_id",
    "invalid_body",
    "peer_scope",
];

/// The codes, besides [`FINAL_CODES`], that leave a message queued or end it
/// on this side: the transient ones a peer may answer and this daemon's own.
const OTHER_CODES: [&str; 10] = [
    "inbox_full",
    "rate_limited",
    "not_implemented",
    "internal",
    "daemon_incompatible",
    "unknown_daemon",
    OFFLINE,
    NO_REPLY,
    BAD_REPLY,
    UNLINKED,
];

/// What of a row's `last_error` an agent may be shown: a code this side knows.
/// Anything else is the other daemon's own string.
pub(crate) fn shown_code(error: &str) -> &'static str {
    FINAL_CODES
        .iter()
        .chain(&OTHER_CODES)
        .find(|code| **code == error)
        .copied()
        .unwrap_or("refused")
}

const MAX_REASON_CHARS: usize = 200;
const MAX_NAME_CHARS: usize = 64;

const OFFLINE: &str = "daemon_offline";
const NO_REPLY: &str = "outcome_unknown";
const BAD_REPLY: &str = "bad_reply";

/// The result of trying to deliver one message to a peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// Stored there. The names are cleaned.
    Delivered(PeerMailDelivered),
    /// A final refusal: one of [`FINAL_CODES`].
    Refused(&'static str),
    /// Answered, or provably never sent: retry. The reason is cleaned.
    NotNow(String),
    /// Sent, or possibly sent, with no usable reply: retry.
    NoAnswer(&'static str),
}

impl Attempt {
    /// From the other daemon's own answer.
    pub(super) fn from_reply(response: Response) -> Self {
        match response {
            Ok(reply) => delivered(reply).map_or(Self::NoAnswer(BAD_REPLY), Self::Delivered),
            Err(refusal) => match FINAL_CODES.iter().find(|code| **code == refusal) {
                Some(code) => Self::Refused(code),
                None => Self::NotNow(
                    clean_label(&refusal, MAX_REASON_CHARS).unwrap_or_else(|| "refused".to_owned()),
                ),
            },
        }
    }

    /// From a request over the dialed link that got no answer.
    pub(super) fn from_link_error(error: PeerCallError) -> Self {
        match error {
            PeerCallError::Offline | PeerCallError::Incompatible | PeerCallError::UnknownDaemon => {
                Self::NotNow(error.to_string())
            }
            PeerCallError::OutcomeUnknown => Self::NoAnswer(NO_REPLY),
        }
    }

    /// From a call over the accepted connection; `None`: there is none.
    pub(super) fn from_call(outcome: Option<Result<Response, CallError>>) -> Self {
        match outcome {
            None => Self::NotNow(OFFLINE.to_owned()),
            Some(Err(_)) => Self::NoAnswer(NO_REPLY),
            Some(Ok(response)) => Self::from_reply(response),
        }
    }
}

/// The reply, if it is one and its ids have the local form.
fn delivered(reply: Reply) -> Option<PeerMailDelivered> {
    let Reply::Json(value) = reply else {
        return None;
    };
    let mut reply: PeerMailDelivered = serde_json::from_value(value).ok()?;
    if !is_room_id(&reply.room_id) || !is_harness_id(&reply.harness_id) {
        return None;
    }
    let clean = |name: Option<String>| name.and_then(|n| clean_label(&n, MAX_NAME_CHARS));
    reply.room_name = clean(reply.room_name);
    reply.harness_name = clean(reply.harness_name);
    Some(reply)
}
