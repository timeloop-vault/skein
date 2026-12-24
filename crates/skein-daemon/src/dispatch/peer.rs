//! The peer group (#1107): what a peer daemon asks over a link. Only a
//! `ConnectionOrigin::Peer` request reaches it (`peer_scope` refuses the rest
//! with `peer_only`). A stub until the handlers exist: every command is
//! refused.

use skein_proto::Response;
use skein_proto::request::PeerRequest;

/// Refuses every command.
pub(super) fn dispatch(_request: &PeerRequest) -> Response {
    Err("not_implemented".to_owned())
}

/// Whether `request` can await anything that yields (#920). `true` for every
/// command: the real handlers will use the blocking pool. No wildcard: a new
/// command has to decide.
pub(super) fn yields(request: &PeerRequest) -> bool {
    match request {
        PeerRequest::MailDeliver { .. }
        | PeerRequest::ListRooms {}
        | PeerRequest::GetRoom { .. }
        | PeerRequest::ListHarnesses { .. }
        | PeerRequest::FindRoomsForPath { .. }
        | PeerRequest::CreateRoom { .. }
        | PeerRequest::CloseRoom { .. }
        | PeerRequest::OpenHarness { .. }
        | PeerRequest::CloseHarness { .. } => true,
    }
}
