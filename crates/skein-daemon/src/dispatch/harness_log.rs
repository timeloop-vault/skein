//! The harness-log group (#794): the recent-rows queries, each an sqlite
//! read on the blocking pool (#171). Newest first.

use std::collections::HashMap;

use skein_proto::Response;
use skein_proto::request::HarnessLogRequest;

use super::{Dispatcher, blocking, json};
use crate::harness_log::context_sizes;

pub(super) async fn dispatch(d: &Dispatcher, request: HarnessLogRequest) -> Response {
    let db = d.db.clone();
    match request {
        HarnessLogRequest::EventsByHarness {
            harness_id,
            since_ms,
            limit,
        } => json(
            &blocking(move || db.recent_harness_events_by_harness(&harness_id, since_ms, limit))
                .await?,
        ),
        HarnessLogRequest::EventsByRoom {
            room_id,
            since_ms,
            limit,
        } => json(
            &blocking(move || db.recent_harness_events_by_room(&room_id, since_ms, limit)).await?,
        ),
        HarnessLogRequest::ActionsByHarness {
            harness_id,
            since_ms,
            limit,
        } => json(
            &blocking(move || db.recent_harness_actions_by_harness(&harness_id, since_ms, limit))
                .await?,
        ),
        HarnessLogRequest::ActionsByRoom {
            room_id,
            since_ms,
            limit,
        } => json(
            &blocking(move || db.recent_harness_actions_by_room(&room_id, since_ms, limit)).await?,
        ),
        HarnessLogRequest::ActionsByRoomAndKind {
            room_id,
            kind,
            since_ms,
            limit,
        } => json(
            &blocking(move || {
                db.recent_harness_actions_by_room_and_kind(&room_id, &kind, since_ms, limit)
            })
            .await?,
        ),
        HarnessLogRequest::ContextSizes { harness_ids } => {
            let session_ids = session_ids(d, &harness_ids);
            json(&blocking(move || context_sizes(&db, &harness_ids, &session_ids)).await?)
        }
    }
}

/// The current session id of each of `harness_ids` that has one, from the
/// room store: the authority on it, not the client.
fn session_ids(d: &Dispatcher, harness_ids: &[String]) -> HashMap<String, String> {
    harness_ids
        .iter()
        .filter_map(|id| {
            let (_, harness) = d.rooms.find_harness(id)?;
            Some((id.clone(), harness.session_id?))
        })
        .collect()
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &HarnessLogRequest) -> bool {
    match request {
        HarnessLogRequest::EventsByHarness { .. }
        | HarnessLogRequest::EventsByRoom { .. }
        | HarnessLogRequest::ActionsByHarness { .. }
        | HarnessLogRequest::ActionsByRoom { .. }
        | HarnessLogRequest::ActionsByRoomAndKind { .. }
        | HarnessLogRequest::ContextSizes { .. } => true,
    }
}
