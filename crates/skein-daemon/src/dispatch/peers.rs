//! The peers group (#1107, #1108, #1109): managing daemon-to-daemon links, on
//! the blocking pool. A link has two sides here: `link`, `unlink` and
//! `setEnabled` work on the links this daemon dials (`PeerLinks`) and are
//! `local_only` from any origin but the local socket; `mint` and `revoke` work
//! on the credentials it accepts (`Devices`); `list` and `setRooms` cover
//! both. `skein://peers-changed` is emitted by those two. Nothing here logs a
//! token.

use std::sync::Arc;

use skein_proto::Response;
use skein_proto::peers::{PeerDirection, PeerEntry, PeerLinkState, PeerList, PeerMinted};
use skein_proto::request::PeersRequest;

use super::{ConnectionOrigin, Dispatcher, blocking, json};
use crate::db::{PeerCredentialRow, PeerStatus};
use crate::devices::Devices;
use crate::peer_link::PeerLinks;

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
    let links = Arc::clone(&d.peer_links);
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
            let peers = blocking(move || {
                let mut peers = links.entries();
                for (row, status) in devices.list_peers(now_ms())? {
                    let live = devices.is_peer_connected(&row.id);
                    peers.push(entry(row, status, live));
                }
                Ok(peers)
            })
            .await?;
            json(&PeerList { peers })
        }
        PeersRequest::SetRooms { daemon_id, allowed } => {
            blocking(move || set_rooms(&links, &devices, &daemon_id, allowed)).await?;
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
        PeersRequest::Link(link) => {
            local_only(device.as_deref())?;
            blocking(move || links.link(link, now_ms())).await?;
            json(&())
        }
        PeersRequest::Unlink { daemon_id } => {
            local_only(device.as_deref())?;
            blocking(move || links.unlink(&daemon_id)).await?;
            json(&())
        }
        PeersRequest::SetEnabled { daemon_id, enabled } => {
            local_only(device.as_deref())?;
            blocking(move || links.set_enabled(&daemon_id, enabled, now_ms())).await?;
            json(&())
        }
    }
}

/// The dialing side is the user's own: a paired device may not steer where
/// this daemon connects.
fn local_only(device: Option<&str>) -> Result<(), String> {
    match device {
        None => Ok(()),
        Some(_) => Err("local_only".to_owned()),
    }
}

/// The rooms switch for a peer in both directions: the dialed link and the
/// active accepted credential, each if there is one. Both are attempted even
/// when one fails, so that switching off reaches as much as it can.
/// `unknown_daemon` only when there is neither.
fn set_rooms(
    links: &PeerLinks,
    devices: &Devices,
    daemon_id: &str,
    allowed: bool,
) -> Result<(), String> {
    let now = now_ms();
    let dialed = links.set_rooms(daemon_id, allowed, now);
    let accepted = devices.set_peer_rooms(daemon_id, allowed, now);
    match (dialed, accepted) {
        (Err(e), _) => Err(e),
        (Ok(true), Err(e)) if e == "unknown_daemon" => Ok(()),
        (Ok(_), accepted) => accepted,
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
/// command: they use the blocking pool. No wildcard: a new command has to
/// decide.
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
