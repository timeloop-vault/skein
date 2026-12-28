//! The linked daemons' part of `list_rooms` (#1113): asked live, else the
//! cache. It never writes the cache. Filters, cursor and limit apply to each
//! daemon on its own.

use skein_proto::peer::{PeerAttribution, PeerRequest, PeerRoomList, PeerRoomSummary};

use super::{RoomSummary, last_status_from, page_after};
use crate::agent_api::daemon_handles::PeerRooms;
use crate::agent_api::state::AgentApiState;
use crate::agent_api::verbs::peer_listing::{
    DaemonRef, DaemonState, DaemonStatus, ask, daemon_reason, refusal,
};
use crate::agent_api::verbs::room_listing::AgentCreatedBy;
use crate::agent_api::verbs::{VerbResult, internal};
use crate::db::CachedRoom;
use crate::peer_ids::qualify;
use crate::peer_rooms::clean;

#[cfg(test)]
mod tests;

/// What of a call applies to a peer's rows.
pub(super) struct Query<'a> {
    pub include_archived: bool,
    pub include_retired: bool,
    /// The caller's room, under `created_by: "me"`.
    pub mine: Option<&'a str>,
    /// The caller's room: whose mail gives `last_status`.
    pub caller_room: &'a str,
    pub lifecycle: Option<&'a [String]>,
    pub limit: usize,
    pub summary: bool,
}

/// A peer's room before the filters.
struct Row {
    out: RoomSummary,
    /// The peer's own, unqualified id.
    bare_id: String,
    /// As the peer sent it: no `daemon_id` is the peer itself.
    created_by: Option<PeerAttribution>,
}

/// Whose rows these are, and what builds their ids and links.
struct Origin<'a> {
    state: &'a AgentApiState,
    peer: &'a DaemonRef,
    own_id: &'a str,
}

impl Origin<'_> {
    /// The fields both a live and a cached row have.
    fn row(
        &self,
        bare_id: &str,
        name: String,
        created_by: Option<PeerAttribution>,
        archived: bool,
        retired: bool,
    ) -> Row {
        let out = RoomSummary {
            room_id: qualify(&self.peer.id, bare_id),
            url: self.state.peer_room_link(&self.peer.id, bare_id),
            name,
            cwd: None,
            repo_root: None,
            branch: None,
            archived,
            retired,
            harness_count: None,
            created_by: clean::seen_here(created_by.as_ref(), &self.peer.id, self.own_id)
                .as_ref()
                .map(AgentCreatedBy::from),
            lead_harness_id: None,
            base_sha: None,
            prompt_first_line: None,
            lifecycle: if archived { "archived" } else { "unknown" }.to_owned(),
            last_status: None,
            daemon: Some(self.peer.clone()),
            stale: false,
        };
        Row {
            out,
            bare_id: bare_id.to_owned(),
            created_by,
        }
    }

    fn live(&self, r: PeerRoomSummary) -> Row {
        let mut row = self.row(&r.room_id, r.name, r.created_by, r.archived, r.retired);
        let out = &mut row.out;
        out.cwd = r.cwd;
        out.repo_root = r.repo_root;
        out.branch = r.branch;
        out.harness_count = usize::try_from(r.harness_count).ok();
        out.lead_harness_id = r.lead_harness_id.map(|h| qualify(&self.peer.id, &h));
        out.base_sha = r.base_sha;
        out.prompt_first_line = r.prompt_first_line;
        out.lifecycle = r.lifecycle;
        row
    }

    fn cached(&self, r: CachedRoom) -> Row {
        let mut row = self.row(&r.id, r.name, r.created_by, r.archived, r.retired);
        row.out.repo_root = r.repo_root;
        row.out.branch = r.branch;
        row.out.stale = true;
        row
    }
}

/// The filters, cursor and limit over one peer's rows, and whether more
/// follow. `since` is a qualified room id.
fn page(
    mut rows: Vec<Row>,
    query: &Query<'_>,
    own_id: &str,
    since: Option<&str>,
) -> VerbResult<(Vec<Row>, bool)> {
    rows.retain(|r| {
        let visible = match (r.out.archived, r.out.retired) {
            (false, _) => true,
            (true, false) => query.include_archived || query.include_retired,
            (true, true) => query.include_retired,
        };
        let mine = query.mine.is_none_or(|room| {
            r.created_by
                .as_ref()
                .is_some_and(|c| c.daemon_id.as_deref() == Some(own_id) && c.room_id == room)
        });
        visible && mine
    });
    let (mut rows, has_more) = page_after(
        rows,
        |r| r.out.room_id.as_str(),
        since,
        |r| {
            query
                .lifecycle
                .is_none_or(|wanted| wanted.contains(&r.out.lifecycle))
        },
        query.limit,
    )?;
    if query.summary {
        for r in &mut rows {
            r.out.summarise();
        }
    }
    Ok((rows, has_more))
}

/// Asks one peer and pages what it said, or what is cached of it.
///
/// # Errors
/// With `since`: why it did not answer when there is neither, and the usual
/// refusal when the cursor is not in the listing.
pub(super) async fn listing(
    state: &AgentApiState,
    peers: &PeerRooms,
    peer: DaemonRef,
    query: &Query<'_>,
    since: Option<&str>,
) -> VerbResult<(Vec<RoomSummary>, DaemonStatus)> {
    let origin = Origin {
        state,
        peer: &peer,
        own_id: &peers.own_daemon_id,
    };
    let mut status = DaemonStatus::new(peer.clone(), DaemonState::Offline);
    let rows: Option<Vec<Row>> =
        match ask::<PeerRoomList>(peers, &peer.id, PeerRequest::ListRooms {}).await {
            Ok(reply) => {
                let reply = clean::room_list(reply);
                status.state = DaemonState::Live;
                status.has_more = Some(reply.has_more);
                status.unreadable_rooms = Some(reply.unreadable_rooms);
                Some(reply.rooms.into_iter().map(|r| origin.live(r)).collect())
            }
            Err(code) => {
                status.reason = Some(daemon_reason(code));
                // It no longer shares them, so what it said before is not shown.
                let cache = if code == "listing_disabled" {
                    None
                } else {
                    state.db.cached_peer_rooms(&peer.id).map_err(internal)?
                };
                cache.map(|cache| {
                    status.state = DaemonState::Stale;
                    status.as_of_ms = Some(cache.as_of_ms);
                    status.has_more = Some(cache.has_more);
                    status.unreadable_rooms = Some(cache.unreadable_rooms);
                    cache.rooms.into_iter().map(|r| origin.cached(r)).collect()
                })
            }
        };
    let Some(rows) = rows else {
        return match since {
            // Nothing to page: say why.
            Some(_) => Err(refusal(status.reason.unwrap_or("daemon_offline"), &peer.id)),
            None => Ok((Vec::new(), status)),
        };
    };
    let (rows, more) = page(rows, query, &peers.own_daemon_id, since)?;
    // After paging: only the rows on the page cost a query.
    let mut rooms = Vec::with_capacity(rows.len());
    for Row {
        mut out, bare_id, ..
    } in rows
    {
        out.last_status = last_status_from(state, Some(&peer.id), &bare_id, query.caller_room)?;
        rooms.push(out);
    }
    status.has_more = Some(more || status.has_more == Some(true));
    Ok((rooms, status))
}

/// The entry of a peer whose rooms this page leaves out, so it is not asked.
pub(super) fn unasked(
    state: &AgentApiState,
    peers: &PeerRooms,
    peer: DaemonRef,
) -> VerbResult<DaemonStatus> {
    if peers.route.is_live(&peer.id) {
        return Ok(DaemonStatus::new(peer, DaemonState::Live));
    }
    let cache = state.db.cached_peer_rooms(&peer.id).map_err(internal)?;
    let mut status = DaemonStatus::new(peer, DaemonState::Offline);
    status.reason = Some("daemon_offline");
    if let Some(cache) = cache {
        status.state = DaemonState::Stale;
        status.as_of_ms = Some(cache.as_of_ms);
    }
    Ok(status)
}
