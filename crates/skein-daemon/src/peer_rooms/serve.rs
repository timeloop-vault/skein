//! The owner side: what this daemon tells a linked one about its own rooms.
//! Never its peers' rooms, never a sign-off, session id, last status or url.
//! Refusals are bare codes. Everything here blocks.

use std::time::Duration;

use serde::Serialize;
use skein_proto::peer::{
    PeerAttribution, PeerHarness, PeerHarnessList, PeerPathMatch, PeerPathMatches, PeerRequest,
    PeerRoomDetail, PeerRoomList, PeerRoomSummary,
};
use skein_proto::{Reply, Response};

use super::limits::{MAX_PATH_BYTES, cap_rows};
use crate::agent_api::AgentApiState;
use crate::agent_api::http::mail_context;
use crate::agent_api::verbs::{
    RoomMiss, harness_snapshots, lead_ids, lifecycle_of, mail_lead_harness, match_rooms, open_room,
    visible_ordered,
};
use crate::db::{CreatedBy, Room};
use crate::peer_ids::is_room_id;
use crate::tool_groups::ToolGroup;

/// Per peer daemon, over all four requests together.
const RATE_CAP: usize = 30;
const RATE_WINDOW: Duration = Duration::from_secs(60);

/// Answers one of the four listing requests from the linked daemon
/// `daemon_id`; any other command is `not_implemented`. The request's form is
/// checked first, then the `directory` tool group, then the rate.
pub(crate) fn answer(state: &AgentApiState, daemon_id: &str, request: &PeerRequest) -> Response {
    let admit = || admit(state, daemon_id);
    match request {
        PeerRequest::ListRooms {} => {
            admit()?;
            reply(&list_rooms(state)?)
        }
        PeerRequest::GetRoom { room_id } => {
            check_room_id(room_id)?;
            admit()?;
            reply(&get_room(state, room_id)?)
        }
        PeerRequest::ListHarnesses { room_id } => {
            if let Some(id) = room_id {
                check_room_id(id)?;
            }
            admit()?;
            reply(&list_harnesses(state, room_id.as_deref())?)
        }
        PeerRequest::FindRoomsForPath { path } => {
            let path = check_path(path)?;
            admit()?;
            reply(&find_rooms_for_path(state, path)?)
        }
        PeerRequest::MailDeliver { .. }
        | PeerRequest::CreateRoom { .. }
        | PeerRequest::CloseRoom { .. }
        | PeerRequest::OpenHarness { .. }
        | PeerRequest::CloseHarness { .. } => Err("not_implemented".to_owned()),
    }
}

fn check_room_id(id: &str) -> Result<(), String> {
    if is_room_id(id) {
        Ok(())
    } else {
        Err("invalid_id".to_owned())
    }
}

/// The path, trimmed as the local verb trims it.
fn check_path(path: &str) -> Result<&str, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || path.len() > MAX_PATH_BYTES {
        return Err("invalid_path".to_owned());
    }
    Ok(trimmed)
}

fn admit(state: &AgentApiState, daemon_id: &str) -> Result<(), String> {
    if !state.tool_groups().allows(ToolGroup::Directory) {
        return Err("listing_disabled".to_owned());
    }
    if !state.check_verb_rate("peer_listing", daemon_id, RATE_WINDOW, RATE_CAP) {
        return Err("peer_cap".to_owned());
    }
    Ok(())
}

fn failed(error: impl std::fmt::Display) -> String {
    tracing::warn!(%error, "peer listing: failed");
    "internal".to_owned()
}

fn reply<T: Serialize>(value: &T) -> Response {
    serde_json::to_value(value).map(Reply::Json).map_err(failed)
}

fn all_rooms(state: &AgentApiState) -> Result<Vec<Room>, String> {
    state.db.all_rooms().map_err(failed)
}

fn attribution(c: &CreatedBy) -> PeerAttribution {
    PeerAttribution {
        daemon_id: c.daemon_id.clone(),
        room_id: c.room_id.clone(),
        harness_id: Some(c.harness_id.clone()),
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn list_rooms(state: &AgentApiState) -> Result<PeerRoomList, String> {
    let rooms = all_rooms(state)?;
    let unreadable_rooms = state.db.unreadable_room_count().map_err(failed)?;
    let mail = mail_context(state);
    let visible = visible_ordered(&rooms, true, true);
    let phases = harness_snapshots(state, &lead_ids(&visible, &mail));
    let rows = visible
        .into_iter()
        .map(|r| PeerRoomSummary {
            room_id: r.id.clone(),
            name: r.name.clone(),
            cwd: r.cwd.clone(),
            repo_root: r.repo_root.clone(),
            branch: r.branch.clone(),
            archived: r.archived.is_some(),
            retired: r.retired.is_some(),
            harness_count: count(r.harnesses.len()),
            created_by: r.created_by.as_ref().map(attribution),
            lead_harness_id: mail_lead_harness(r, mail.policy, mail.agent_sees_mcp)
                .map(|h| h.id.clone()),
            base_sha: r.created_by.as_ref().and_then(|c| c.base_sha.clone()),
            prompt_first_line: r
                .created_by
                .as_ref()
                .and_then(|c| c.prompt_first_line.clone()),
            lifecycle: lifecycle_of(r, &mail, &phases),
        })
        .collect();
    let (rooms, has_more) = cap_rows(rows);
    Ok(PeerRoomList {
        rooms,
        has_more,
        unreadable_rooms,
    })
}

/// The harness rows of `rooms`, in order.
fn harness_rows(state: &AgentApiState, rooms: &[&Room]) -> Vec<PeerHarness> {
    let ids: Vec<String> = rooms
        .iter()
        .flat_map(|r| r.harnesses.iter().map(|h| h.id.clone()))
        .collect();
    let snapshots = harness_snapshots(state, &ids);
    rooms
        .iter()
        .flat_map(|r| r.harnesses.iter().map(move |h| (r, h)))
        .map(|(r, h)| {
            let snap = snapshots.get(&h.id);
            PeerHarness {
                room_id: r.id.clone(),
                room_name: r.name.clone(),
                harness_id: h.id.clone(),
                name: h.name.clone(),
                kind: h.kind.clone(),
                agent: h.agent.clone(),
                phase: snap.map_or_else(|| "unknown".to_owned(), |s| s.phase.clone()),
                outstanding_subagents: snap.and_then(|s| s.subagents),
                outstanding_background_tasks: snap.and_then(|s| s.background_tasks),
            }
        })
        .collect()
}

fn find_open<'a>(rooms: &'a [Room], room_id: &str) -> Result<&'a Room, String> {
    open_room(rooms, room_id).map_err(|miss| {
        match miss {
            RoomMiss::Unknown => "not_found",
            RoomMiss::Archived => "archived",
        }
        .to_owned()
    })
}

fn get_room(state: &AgentApiState, room_id: &str) -> Result<PeerRoomDetail, String> {
    let rooms = all_rooms(state)?;
    let room = find_open(&rooms, room_id)?;
    // The reply has no `hasMore`; the caps only guard its size.
    let (harnesses, _) = cap_rows(harness_rows(state, &[room]));
    Ok(PeerRoomDetail {
        room_id: room.id.clone(),
        name: room.name.clone(),
        cwd: room.cwd.clone(),
        repo_root: room.repo_root.clone(),
        branch: room.branch.clone(),
        created_by: room.created_by.as_ref().map(attribution),
        base_sha: room.created_by.as_ref().and_then(|c| c.base_sha.clone()),
        prompt_first_line: room
            .created_by
            .as_ref()
            .and_then(|c| c.prompt_first_line.clone()),
        harnesses,
    })
}

fn list_harnesses(state: &AgentApiState, room_id: Option<&str>) -> Result<PeerHarnessList, String> {
    let rooms = all_rooms(state)?;
    let selected: Vec<&Room> = match room_id {
        Some(id) => vec![find_open(&rooms, id)?],
        None => rooms.iter().filter(|r| r.archived.is_none()).collect(),
    };
    let (harnesses, has_more) = cap_rows(harness_rows(state, &selected));
    Ok(PeerHarnessList {
        harnesses,
        has_more,
    })
}

fn find_rooms_for_path(state: &AgentApiState, path: &str) -> Result<PeerPathMatches, String> {
    let rooms = all_rooms(state)?;
    let unreadable_rooms = state.db.unreadable_room_count().map_err(failed)?;
    let rows = match_rooms(&rooms, path)
        .into_iter()
        .map(|m| PeerPathMatch {
            room_id: m.room_id,
            name: m.name,
            cwd: m.cwd,
            repo_root: m.repo_root,
            branch: m.branch,
            archived: m.archived,
            safe_to_remove: m.safe_to_remove,
            retired: m.retired,
            repo_mismatch: m.repo_mismatch,
            match_kind: m.match_kind,
        })
        .collect();
    let (rooms, has_more) = cap_rows(rows);
    Ok(PeerPathMatches {
        rooms,
        has_more,
        unreadable_rooms,
    })
}
