//! The peers group (#1107, #1108): managing daemon-to-daemon links. So far
//! the accepting side: `mint`, `list`, `setRooms` and `revoke` work on the
//! peer credentials, on the blocking pool. The dialing side (`link`, `unlink`,
//! `setEnabled`) is `not_implemented`, and `local_only` from any origin but
//! the local socket. No `skein://peers-changed` event is emitted yet; it
//! belongs to #1109. Nothing here logs a token.

use skein_proto::Response;
use skein_proto::peers::{PeerDirection, PeerEntry, PeerLinkState, PeerList, PeerMinted};
use skein_proto::request::PeersRequest;

use super::{ConnectionOrigin, Dispatcher, blocking, json};
use crate::db::{PeerCredentialRow, PeerStatus};

pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    request: PeersRequest,
) -> Response {
    // Who is asking: `None` is the local socket, else the paired device.
    // A peer daemon manages no links (`peer_scope` has refused it already).
    let device = match origin {
        ConnectionOrigin::Local => None,
        ConnectionOrigin::Remote { device_id } => Some(device_id.clone()),
        ConnectionOrigin::Peer { .. } => return Err("peer_scope".to_owned()),
    };
    let devices = d.devices.clone();
    match request {
        PeersRequest::Mint {
            peer_daemon_id,
            name,
        } => {
            let own = d.identity.daemon_id.clone();
            let minted = blocking(move || {
                let m =
                    devices.mint_peer(&own, &peer_daemon_id, &name, device.as_deref(), now_ms())?;
                Ok(PeerMinted {
                    token: m.token.expose().to_owned(),
                    credential_id: m.credential_id,
                })
            })
            .await?;
            json(&minted)
        }
        PeersRequest::List => {
            let rows = blocking(move || devices.list_peers(now_ms())).await?;
            json(&PeerList {
                peers: rows
                    .into_iter()
                    .map(|(r, status)| {
                        let live = d.devices.is_peer_connected(&r.id);
                        entry(r, status, live)
                    })
                    .collect(),
            })
        }
        PeersRequest::SetRooms { daemon_id, allowed } => {
            blocking(move || devices.set_peer_rooms(&daemon_id, allowed, now_ms())).await?;
            json(&())
        }
        PeersRequest::Revoke {
            daemon_id,
            credential_id,
        } => {
            blocking(move || devices.revoke_peer(&daemon_id, credential_id.as_deref(), now_ms()))
                .await?;
            json(&())
        }
        PeersRequest::Link(_) | PeersRequest::Unlink { .. } | PeersRequest::SetEnabled { .. } => {
            Err(match device {
                None => "not_implemented",
                Some(_) => "local_only",
            }
            .to_owned())
        }
    }
}

fn now_ms() -> i64 {
    crate::review::now_ms()
}

/// An accepted credential as `list` shows it. An inactive one is `refused`
/// and grants nothing, so its rooms switch reads off.
fn entry(row: PeerCredentialRow, status: PeerStatus, live: bool) -> PeerEntry {
    let (state, reason) = match status {
        PeerStatus::Active if live => (PeerLinkState::Live, None),
        PeerStatus::Active => (PeerLinkState::Offline, None),
        PeerStatus::Revoked => (PeerLinkState::Refused, Some("revoked")),
        PeerStatus::Expired => (PeerLinkState::Refused, Some("expired")),
    };
    PeerEntry {
        daemon_id: row.peer_daemon_id,
        label: row.name,
        direction: PeerDirection::Accepted,
        credential_id: Some(row.id),
        minted_by_device_id: row.minted_by_device_id,
        state,
        reason: reason.map(str::to_owned),
        rooms_allowed: status == PeerStatus::Active && row.rooms_allowed,
        changed_ms: u64::try_from(row.changed_ms).unwrap_or(0),
    }
}

/// Whether `request` can await anything that yields (#920). `true` for every
/// command: they use the blocking pool (the dialing ones will). No wildcard: a
/// new command has to decide.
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
