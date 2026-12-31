//! `get_room` and `list_harnesses` on linked daemons (#1113). Live only: a
//! daemon that does not answer shows nothing of itself.

use futures_util::future::join_all;
use skein_proto::peer::{PeerHarness, PeerHarnessList, PeerRequest, PeerRoomDetail};

use super::{AgentCreatedBy, GetRoomOut, HarnessListing, HarnessSummary};
use crate::agent_api::state::AgentApiState;
use crate::agent_api::verbs::VerbResult;
use crate::agent_api::verbs::peer_listing::{
    DaemonRef, DaemonState, DaemonStatus, ask, daemon_reason, linked_peers, reach, refusal,
};
use crate::peer_ids::qualify;
use crate::peer_rooms::clean;

const NO_SIGNOFF: &str = "a sign-off is not shared between linked daemons; \
     only the machine that holds the room knows whether one is required and \
     whether it is signed off";

/// One open room of a linked daemon.
pub(super) async fn room(
    state: &AgentApiState,
    daemon_id: &str,
    room_id: &str,
) -> VerbResult<GetRoomOut> {
    let (peers, peer) = reach(state, daemon_id)?;
    let request = PeerRequest::GetRoom {
        room_id: room_id.to_owned(),
    };
    let reply = ask::<PeerRoomDetail>(peers, daemon_id, request)
        .await
        .map_err(|code| refusal(code, daemon_id))?;
    let r = clean::room_detail(reply)
        .filter(|r| r.room_id == room_id && r.harnesses.iter().all(|h| h.room_id == room_id))
        .ok_or_else(|| refusal("bad_reply", daemon_id))?;
    let created_by = clean::seen_here(r.created_by.as_ref(), daemon_id, &peers.own_daemon_id);
    Ok(GetRoomOut {
        room_id: qualify(daemon_id, room_id),
        url: state.peer_room_link(daemon_id, room_id),
        name: r.name,
        cwd: r.cwd,
        repo_root: r.repo_root,
        branch: r.branch,
        created_by: created_by.as_ref().map(AgentCreatedBy::from),
        base_sha: r.base_sha,
        prompt_first_line: r.prompt_first_line,
        harnesses: r
            .harnesses
            .into_iter()
            .map(|h| HarnessSummary {
                harness_id: qualify(daemon_id, &h.harness_id),
                url: state.peer_harness_link(daemon_id, room_id, &h.harness_id),
                name: h.name,
                kind: h.kind,
                agent: h.agent,
                session_id: None,
                phase: h.phase,
                outstanding_subagents: h.outstanding_subagents,
                outstanding_background_tasks: h.outstanding_background_tasks,
            })
            .collect(),
        signoff: None,
        signoff_unavailable: Some(NO_SIGNOFF.to_owned()),
        daemon: Some(peer),
    })
}

/// The harnesses of one room of a linked daemon.
pub(super) async fn room_harnesses(
    state: &AgentApiState,
    daemon_id: &str,
    room_id: &str,
) -> VerbResult<super::ListHarnessesOut> {
    let (peers, peer) = reach(state, daemon_id)?;
    let request = PeerRequest::ListHarnesses {
        room_id: Some(room_id.to_owned()),
    };
    let reply = ask::<PeerHarnessList>(peers, daemon_id, request)
        .await
        .map_err(|code| refusal(code, daemon_id))?;
    let reply = clean::harness_list(reply);
    if reply.harnesses.iter().any(|h| h.room_id != room_id) {
        return Err(refusal("bad_reply", daemon_id));
    }
    let mut status = DaemonStatus::new(peer.clone(), DaemonState::Live);
    status.has_more = Some(reply.has_more);
    Ok(super::ListHarnessesOut {
        harnesses: rows(state, &peer, reply.harnesses),
        daemons: vec![status],
    })
}

/// Every linked daemon's harnesses, asked concurrently.
pub(super) async fn all_harnesses(
    state: &AgentApiState,
) -> VerbResult<(Vec<HarnessListing>, Vec<DaemonStatus>)> {
    let mut harnesses = Vec::new();
    let mut daemons = Vec::new();
    let Some(peers) = state.peer_rooms() else {
        return Ok((harnesses, daemons));
    };
    let asks = linked_peers(peers)?.into_iter().map(|peer| async move {
        let request = PeerRequest::ListHarnesses { room_id: None };
        let answer = ask::<PeerHarnessList>(peers, &peer.id, request).await;
        (peer, answer)
    });
    for (peer, answer) in join_all(asks).await {
        let mut status = DaemonStatus::new(peer.clone(), DaemonState::Offline);
        match answer {
            Ok(reply) => {
                let reply = clean::harness_list(reply);
                status.state = DaemonState::Live;
                status.has_more = Some(reply.has_more);
                harnesses.extend(rows(state, &peer, reply.harnesses));
            }
            Err(code) => status.reason = Some(daemon_reason(code)),
        }
        daemons.push(status);
    }
    Ok((harnesses, daemons))
}

/// Cleaned rows as this daemon shows them.
fn rows(state: &AgentApiState, peer: &DaemonRef, rows: Vec<PeerHarness>) -> Vec<HarnessListing> {
    rows.into_iter()
        .map(|h| HarnessListing {
            room_id: qualify(&peer.id, &h.room_id),
            room_name: h.room_name,
            harness_id: qualify(&peer.id, &h.harness_id),
            url: state.peer_harness_link(&peer.id, &h.room_id, &h.harness_id),
            name: h.name,
            kind: h.kind,
            agent: h.agent,
            session_id: None,
            phase: h.phase,
            outstanding_subagents: h.outstanding_subagents,
            outstanding_background_tasks: h.outstanding_background_tasks,
            daemon: Some(peer.clone()),
        })
        .collect()
}
