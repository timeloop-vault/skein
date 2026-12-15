//! Applying one mutation to the in-memory room list (#729).

use std::collections::HashSet;

use skein_proto::room_mutations::RoomMutation;
use skein_proto::rooms::{Harness, Room};

use crate::harness_argv::return_to_tool;

use super::structural::{harness_key_eq, room_key_eq};

/// What one applied mutation did, for the batch's change list and
/// persistence bookkeeping.
#[derive(Debug, Default)]
pub(super) struct Applied {
    /// A room whose final state must be reported and written.
    pub touched: Option<String>,
    /// A room that was removed.
    pub removed: Option<String>,
    /// The order of the rooms changed (create, remove or reorder).
    pub order: bool,
    pub structural: bool,
}

/// Apply `mutation` to `rooms`. `Err` carries the skip reason.
pub(super) fn apply_one(
    rooms: &mut Vec<Room>,
    mutation: RoomMutation,
) -> Result<Applied, &'static str> {
    match mutation {
        RoomMutation::CreateRoom { mut room } => {
            if rooms.iter().any(|r| r.id == room.id) {
                return Err("exists");
            }
            room.revision = 0; // the store owns it (#756)
            room.gate = None; // the daemon decides it (#842)
            room.harnesses.iter_mut().for_each(clear_daemon_owned);
            let id = room.id.clone();
            rooms.push(room);
            Ok(Applied {
                touched: Some(id),
                order: true,
                structural: true,
                ..Applied::default()
            })
        }
        RoomMutation::UpdateRoom { room } => {
            let slot = find(rooms, &room.id)?;
            let mut next = room;
            next.harnesses = std::mem::take(&mut slot.harnesses);
            next.revision = slot.revision; // the store owns it (#756)
            next.gate = slot.gate; // so does the daemon (#842)
            next.repo_root.clone_from(&slot.repo_root); // and the repo facts
            next.repo_identity.clone_from(&slot.repo_identity);
            let structural = !room_key_eq(slot, &next);
            if slot.archived.is_some() && next.archived.is_none() {
                return_harnesses_to_tool(&mut next);
            }
            let id = next.id.clone();
            *slot = next;
            Ok(touched(id, structural))
        }
        RoomMutation::RemoveRoom { room_id } => {
            let Some(pos) = rooms.iter().position(|r| r.id == room_id) else {
                return Err("absent");
            };
            rooms.remove(pos);
            Ok(Applied {
                removed: Some(room_id),
                order: true,
                structural: true,
                ..Applied::default()
            })
        }
        RoomMutation::ReorderRooms { room_ids } => {
            reorder(rooms, &room_ids, |r| &r.id);
            Ok(Applied {
                order: true,
                structural: true,
                ..Applied::default()
            })
        }
        RoomMutation::PutHarness {
            room_id,
            mut harness,
        } => {
            let room = find(rooms, &room_id)?;
            let structural =
                if let Some(slot) = room.harnesses.iter_mut().find(|h| h.id == harness.id) {
                    keep_daemon_owned(slot, &mut harness);
                    let s = !harness_key_eq(slot, &harness);
                    *slot = harness;
                    s
                } else {
                    clear_daemon_owned(&mut harness);
                    room.harnesses.push(harness);
                    true
                };
            Ok(touched(room_id, structural))
        }
        RoomMutation::RemoveHarness {
            room_id,
            harness_id,
        } => {
            let room = find(rooms, &room_id)?;
            let Some(pos) = room.harnesses.iter().position(|h| h.id == harness_id) else {
                return Err("absent");
            };
            room.harnesses.remove(pos);
            Ok(touched(room_id, true))
        }
        RoomMutation::ReorderHarnesses {
            room_id,
            harness_ids,
        } => {
            let room = find(rooms, &room_id)?;
            reorder(&mut room.harnesses, &harness_ids, |h| &h.id);
            Ok(touched(room_id, true))
        }
    }
}

/// #755: `session_id` and `opencode_version` are daemon-owned. They are
/// written only through `RoomStore::edit_harness(es)`; a client's whole-record
/// put of an existing harness cannot change them, so the stored values win.
fn keep_daemon_owned(slot: &Harness, incoming: &mut Harness) {
    incoming.session_id.clone_from(&slot.session_id);
    incoming.opencode_version.clone_from(&slot.opencode_version);
    incoming.desired_run = slot.desired_run;
    incoming.restart_gen = slot.restart_gen;
    incoming.front_end = slot.front_end;
    incoming.launch.clone_from(&slot.launch);
    incoming.shell_claim.clone_from(&slot.shell_claim);
    incoming.last_size = slot.last_size;
}

/// #759: a harness arriving as new cannot be created stopped or carry a
/// restart generation; only intents write those. #758: nor can it arrive
/// with a shell claim (a claim names a live process of THIS record). Its
/// `launch` is kept: a record born in a shell launch is a creation choice,
/// and the agent verbs build `None` anyway.
pub(super) fn clear_daemon_owned(harness: &mut Harness) {
    harness.desired_run = None;
    harness.restart_gen = None;
    harness.front_end = None;
    harness.shell_claim = None;
    harness.last_size = None;
}

/// #745/#758: reopening a room returns every harness left in the post-exit
/// shell to its tool, with or without a live claim (the session id stays).
/// Kinds without a tool-plus-shell shape are untouched. The client's
/// write-back can no longer clear `launch`/`shellClaim`, so the daemon does.
pub(super) fn return_harnesses_to_tool(room: &mut Room) {
    for h in &mut room.harnesses {
        return_to_tool(h);
    }
}

fn touched(id: String, structural: bool) -> Applied {
    Applied {
        touched: Some(id),
        structural,
        ..Applied::default()
    }
}

pub(super) fn find<'a>(rooms: &'a mut [Room], id: &str) -> Result<&'a mut Room, &'static str> {
    rooms.iter_mut().find(|r| r.id == id).ok_or("unknown_room")
}

/// Listed ids take the listed order; unknown ids are ignored; unlisted
/// items keep their relative order after the listed ones.
pub(super) fn reorder<T>(items: &mut [T], ids: &[String], id_of: impl Fn(&T) -> &str) {
    let mut rank: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut seen = HashSet::new();
    for id in ids {
        if seen.insert(id.as_str()) {
            let next = rank.len();
            rank.insert(id.as_str(), next);
        }
    }
    // Stable sort: unlisted items share the highest rank and keep order.
    items.sort_by_key(|item| rank.get(id_of(item)).copied().unwrap_or(usize::MAX));
}
