//! The peers group (#1107): manages daemon-to-daemon links.
//! A stub until the handlers exist: every command is refused.

use skein_proto::Response;
use skein_proto::request::PeersRequest;

/// Refuses every command, for every origin.
pub(super) fn dispatch(_request: &PeersRequest) -> Response {
    Err("not_implemented".to_owned())
}

/// Whether `request` can await anything that yields (#920). `true` for every
/// command: the real handlers will use the blocking pool. No wildcard: a new
/// command has to decide.
pub(super) fn yields(request: &PeersRequest) -> bool {
    match request {
        PeersRequest::Mint { .. }
        | PeersRequest::Link(_)
        | PeersRequest::Unlink { .. }
        | PeersRequest::SetEnabled { .. }
        | PeersRequest::List
        | PeersRequest::SetRooms { .. }
        | PeersRequest::Revoke { .. } => true,
    }
}
