//! The asker side's check of what a peer replied: nothing of a reply is used
//! before it has been through here. Ids must have the local form, text is made
//! safe and capped, and words from a closed set are held to it. Pure.

use serde::de::DeserializeOwned;
use skein_proto::Reply;
use skein_proto::peer::{
    PeerAttribution, PeerHarness, PeerHarnessList, PeerPathMatches, PeerRoomDetail, PeerRoomList,
};

use super::limits::cap_rows;
use crate::agent_api::verbs::KNOWN_PHASES;
use crate::devices::clean_label;
use crate::peer_ids::{canonical_daemon_id, is_harness_id, is_room_id};

#[cfg(test)]
mod tests;

const NAME_CHARS: usize = 64;
const LINE_CHARS: usize = 200;
const PATH_CHARS: usize = 1024;
/// A SHA-256 object id.
const MAX_SHA_CHARS: usize = 64;

const UNKNOWN: &str = "unknown";
const MATCHES: [&str; 3] = ["cwd", "inside_room", "contains_room"];

/// The typed reply; `None`: it is not one (`bad_reply`).
pub(crate) fn decode<T: DeserializeOwned>(reply: Reply) -> Option<T> {
    let Reply::Json(value) = reply else {
        return None;
    };
    serde_json::from_value(value).ok()
}

/// `has_more` also says that rows were dropped here.
pub(crate) fn room_list(mut reply: PeerRoomList) -> PeerRoomList {
    let before = reply.rooms.len();
    reply.rooms.retain(|r| is_room_id(&r.room_id));
    let bad = reply.rooms.len() < before;
    let (mut rooms, capped) = cap_rows(reply.rooms);
    for r in &mut rooms {
        r.name = text(&r.name, NAME_CHARS);
        r.cwd = optional(r.cwd.take(), PATH_CHARS);
        r.repo_root = optional(r.repo_root.take(), PATH_CHARS);
        r.branch = optional(r.branch.take(), LINE_CHARS);
        r.created_by = r.created_by.take().and_then(attribution);
        r.lead_harness_id = r.lead_harness_id.take().filter(|id| is_harness_id(id));
        r.base_sha = r.base_sha.take().filter(|sha| is_sha(sha));
        r.prompt_first_line = optional(r.prompt_first_line.take(), LINE_CHARS);
        if r.lifecycle != "archived" && !KNOWN_PHASES.contains(&r.lifecycle.as_str()) {
            UNKNOWN.clone_into(&mut r.lifecycle);
        }
    }
    reply.rooms = rooms;
    reply.has_more |= bad || capped;
    reply
}

/// `None`: the room itself has no valid id (`bad_reply`).
pub(crate) fn room_detail(mut reply: PeerRoomDetail) -> Option<PeerRoomDetail> {
    if !is_room_id(&reply.room_id) {
        return None;
    }
    reply.name = text(&reply.name, NAME_CHARS);
    reply.cwd = optional(reply.cwd.take(), PATH_CHARS);
    reply.repo_root = optional(reply.repo_root.take(), PATH_CHARS);
    reply.branch = optional(reply.branch.take(), LINE_CHARS);
    reply.created_by = reply.created_by.take().and_then(attribution);
    reply.base_sha = reply.base_sha.take().filter(|sha| is_sha(sha));
    reply.prompt_first_line = optional(reply.prompt_first_line.take(), LINE_CHARS);
    reply.harnesses = harnesses(reply.harnesses).0;
    Some(reply)
}

pub(crate) fn harness_list(mut reply: PeerHarnessList) -> PeerHarnessList {
    let (rows, dropped) = harnesses(reply.harnesses);
    reply.harnesses = rows;
    reply.has_more |= dropped;
    reply
}

pub(crate) fn path_matches(mut reply: PeerPathMatches) -> PeerPathMatches {
    let before = reply.rooms.len();
    reply.rooms.retain(|r| {
        is_room_id(&r.room_id)
            && MATCHES.contains(&r.match_kind.as_str())
            && clean_label(&r.cwd, PATH_CHARS).is_some()
    });
    let bad = reply.rooms.len() < before;
    let (mut rooms, capped) = cap_rows(reply.rooms);
    for r in &mut rooms {
        r.name = text(&r.name, NAME_CHARS);
        r.cwd = text(&r.cwd, PATH_CHARS);
        r.repo_root = optional(r.repo_root.take(), PATH_CHARS);
        r.branch = optional(r.branch.take(), LINE_CHARS);
    }
    reply.rooms = rooms;
    reply.has_more |= bad || capped;
    reply
}

/// `createdBy` of a peer's row as this daemon names it: no `daemon_id` is
/// this daemon. The peer's own reply leaves it out for itself.
pub(crate) fn seen_here(
    created_by: Option<&PeerAttribution>,
    peer_id: &str,
    own_id: &str,
) -> Option<PeerAttribution> {
    let mut seen = created_by?.clone();
    let daemon_id = seen.daemon_id.as_deref().unwrap_or(peer_id);
    seen.daemon_id = (daemon_id != own_id).then(|| daemon_id.to_owned());
    Some(seen)
}

/// The rows with valid ids that fit the caps, and whether any were dropped.
fn harnesses(mut rows: Vec<PeerHarness>) -> (Vec<PeerHarness>, bool) {
    let before = rows.len();
    rows.retain(|h| is_room_id(&h.room_id) && is_harness_id(&h.harness_id));
    let bad = rows.len() < before;
    let (mut rows, capped) = cap_rows(rows);
    for h in &mut rows {
        h.room_name = text(&h.room_name, NAME_CHARS);
        h.name = text(&h.name, NAME_CHARS);
        h.kind = text(&h.kind, NAME_CHARS);
        h.agent = optional(h.agent.take(), NAME_CHARS);
        if !KNOWN_PHASES.contains(&h.phase.as_str()) {
            UNKNOWN.clone_into(&mut h.phase);
        }
    }
    (rows, bad || capped)
}

/// The whole attribution or none; the daemon id comes out canonical.
fn attribution(mut c: PeerAttribution) -> Option<PeerAttribution> {
    if !is_room_id(&c.room_id) || c.harness_id.as_deref().is_some_and(|h| !is_harness_id(h)) {
        return None;
    }
    if let Some(daemon_id) = &c.daemon_id {
        c.daemon_id = Some(canonical_daemon_id(daemon_id).ok()?);
    }
    Some(c)
}

fn is_sha(sha: &str) -> bool {
    (1..=MAX_SHA_CHARS).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn text(value: &str, max: usize) -> String {
    clean_label(value, max).unwrap_or_default()
}

fn optional(value: Option<String>, max: usize) -> Option<String> {
    value.and_then(|v| clean_label(&v, max))
}
