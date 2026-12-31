//! Which origin may send which request group (#1108), the first thing
//! `dispatch_with` checks: before the remote gate, any handler and any
//! stream check.
//!
//! A [`ConnectionOrigin::Peer`] connection may send the `peer` group and
//! nothing else (`peer_scope`, except the `accept` group, which answers
//! `local_only` to every non-local origin, #1208); no other origin may send
//! the `peer` group (`peer_only`), so its caller is always an authenticated peer daemon. This is the one rule: a
//! transport that acts on a decoded request before dispatching it (opening a
//! stream) calls [`check`] first.

use skein_proto::Request;

use super::ConnectionOrigin;

/// A peer asked for something outside the `peer` group.
pub(crate) const PEER_SCOPE: &str = "peer_scope";
/// A peer asked for the `accept` group, which is the local owner's (#1208).
const LOCAL_ONLY: &str = "local_only";
/// Someone who is not a peer asked for the `peer` group.
const PEER_ONLY: &str = "peer_only";

/// Whether `origin` may send `request`. Pure; [`check`] is this plus the log.
///
/// # Errors
/// `peer_scope`, `local_only` or `peer_only`.
fn allow(origin: &ConnectionOrigin, request: &Request) -> Result<(), &'static str> {
    let from_peer = match origin {
        ConnectionOrigin::Local | ConnectionOrigin::Remote { .. } => false,
        ConnectionOrigin::Peer { .. } => true,
    };
    // No wildcard: a new request group has to be placed here, and belongs in
    // the `false` arm unless a peer daemon is meant to send it.
    let for_peer = match request {
        Request::Peer(_) => true,
        Request::Rooms(_)
        | Request::Git(_)
        | Request::Fs(_)
        | Request::SpawnEnv(_)
        | Request::Resume(_)
        | Request::HermesProfile(_)
        | Request::HarnessArgv(_)
        | Request::ReviewSurface(_)
        | Request::Review(_)
        | Request::Phase(_)
        | Request::Delivery(_)
        | Request::Runner(_)
        | Request::Pty(_)
        | Request::HarnessEvents(_)
        | Request::HermesActions(_)
        | Request::HarnessLog(_)
        | Request::Todos(_)
        | Request::AgentApi(_)
        | Request::Design(_)
        | Request::Daemon(_)
        | Request::PlanUsage(_)
        | Request::Structured(_)
        | Request::Workspaces(_)
        | Request::Devices(_)
        | Request::Accept(_)
        | Request::Telemetry(_)
        | Request::Peers(_) => false,
    };
    match (from_peer, for_peer) {
        (true, false) if matches!(request, Request::Accept(_)) => Err(LOCAL_ONLY),
        (true, false) => Err(PEER_SCOPE),
        (false, true) => Err(PEER_ONLY),
        (true, true) | (false, false) => Ok(()),
    }
}

/// Refuses a request `origin` may not send, with one `info` line that names
/// the request and the code (and a peer's ids), never the payload.
///
/// # Errors
/// The bare refusal code, `peer_scope`, `local_only` or `peer_only`.
pub(crate) fn check(origin: &ConnectionOrigin, request: &Request) -> Result<(), String> {
    allow(origin, request).map_err(|code| {
        let name = request.name_parts();
        if let ConnectionOrigin::Peer {
            peer_daemon_id,
            credential_id,
        } = origin
        {
            tracing::info!(
                peer = %peer_daemon_id,
                credential = credential_id.as_deref().map(tracing::field::display),
                request = %name,
                code,
                "peer request refused"
            );
        } else {
            tracing::info!(request = %name, code, "request refused");
        }
        code.to_owned()
    })
}

#[cfg(test)]
mod tests;
