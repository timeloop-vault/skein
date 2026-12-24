//! Helpers the room commands share (#729, #756): the batch bookkeeping and
//! the list edits.

use std::collections::HashSet;

use skein_proto::rooms::{Harness, Room};

use crate::harness_argv::return_to_tool;

/// What one applied command did, for the batch's change list and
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
    harness.session_options.clear();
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
