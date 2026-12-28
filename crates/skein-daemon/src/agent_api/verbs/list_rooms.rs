//! `list_rooms` (#356, filtering and paging #612): every room Skein
//! holds, newest first, archived and retired ones hidden by default. Then
//! those of each linked daemon (#1113, `list_rooms/peers.rs`).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use super::mail::MailContext;
use super::mail_routing::mail_lead_harness;
use super::peer_listing::{DaemonRef, DaemonStatus, find_peer, linked_peers};
use super::room_listing::{
    AgentCreatedBy, HarnessSnapshot, KNOWN_PHASES, LastStatus, harness_snapshots,
};
use super::shared::first_non_empty_line;
use super::{VerbError, VerbResult, internal};
use crate::agent_api::auth::Caller;
use crate::agent_api::state::AgentApiState;
use crate::db::Room;
use crate::peer_ids::{Target, qualify};

mod peers;

/// `list_rooms`'s default and cap on how many rooms one call returns,
/// the same shape as `message_history`'s: `limit: 0` means "no opinion"
/// and takes the default rather than being refused.
const DEFAULT_ROOMS_LIMIT: u32 = 50;
const MAX_ROOMS_LIMIT: u32 = 500;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ListRoomsArgs {
    /// The only accepted value is `"me"` — every other non-`None` value
    /// is refused rather than silently ignored, since a typo here
    /// (`"mine"`, `"self"`) would otherwise read as "show me
    /// everything" and a director would never notice its filter never
    /// applied.
    #[serde(default)]
    pub created_by: Option<String>,
    /// Archived rooms are left out unless this is true.
    #[serde(default)]
    pub include_archived: bool,
    /// Retired rooms (archived history, #417) are left out unless this
    /// is true; it implies `include_archived`, since retired is a subset.
    #[serde(default)]
    pub include_retired: bool,
    /// Keep only rooms whose `lifecycle` is in the list: `"archived"`,
    /// `"unknown"` or one of the activity phases. Anything else is
    /// refused (same reasoning as `created_by`). Empty = no filter.
    #[serde(default)]
    pub lifecycle: Option<Vec<String>>,
    /// Rooms per page: `None` or 0 → 50, clamped to 500.
    #[serde(default)]
    pub limit: Option<u32>,
    /// A room id cursor, exclusive: the page starts after it. A linked
    /// daemon's `<daemonId>/<id>` pages that daemon alone.
    #[serde(default)]
    pub since: Option<String>,
    /// `"full"` (default) or `"summary"` (drops the bulky fields).
    #[serde(default)]
    pub fields: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct RoomSummary {
    pub room_id: String,
    /// Clickable link to the room (#812); absent without a deep-link scheme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub archived: bool,
    pub retired: bool,
    /// Absent for a cached row of a linked daemon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<AgentCreatedBy>,
    /// The harness `send_message` would actually reach if addressed to
    /// this room id — `None` when nothing in the room could read mail
    /// at all (see `mail_lead_harness`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_harness_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_first_line: Option<String>,
    /// `"archived"`, one of [`KNOWN_PHASES`] (the lead harness's own),
    /// or `"unknown"` — never a guess.
    pub lifecycle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_status: Option<LastStatus>,
    /// Set for a linked daemon's room.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daemon: Option<DaemonRef>,
    /// The row comes from the cache of an earlier answer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

impl RoomSummary {
    /// `fields: "summary"`.
    fn summarise(&mut self) {
        self.cwd = None;
        self.repo_root = None;
        self.created_by = None;
        self.lead_harness_id = None;
        self.base_sha = None;
        self.prompt_first_line = None;
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct ListRoomsOut {
    pub rooms: Vec<RoomSummary>,
    /// More rooms of this daemon follow this page; pass its last `room_id`
    /// as `since`. A linked daemon has its own in `daemons`.
    pub has_more: bool,
    /// The count of rooms Skein holds but could not parse (see
    /// `FindRoomsForPathOut::unreadable_rooms`), so a director reading a
    /// short list here knows whether it might be short for that reason
    /// rather than because it truly created no more.
    pub unreadable_rooms: u32,
    /// One per linked daemon.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub daemons: Vec<DaemonStatus>,
}

/// Which daemon a call pages.
enum Cursor {
    /// This one's rooms; with no id, also every peer's.
    Local(Option<String>),
    /// That peer's rooms alone, after this qualified id.
    Peer { daemon_id: String, since: String },
}

fn cursor(since: Option<&str>, own_daemon_id: &str) -> VerbResult<Cursor> {
    let Some(since) = since else {
        return Ok(Cursor::Local(None));
    };
    match Target::parse(since, own_daemon_id) {
        Ok(Target::Local(id)) => Ok(Cursor::Local(Some(id))),
        Ok(Target::Foreign { daemon_id, id }) => Ok(Cursor::Peer {
            since: qualify(&daemon_id, &id),
            daemon_id,
        }),
        Err(code) => Err(VerbError::Refused(format!(
            "{code}: `since` is a room id, or <daemonId>/<id> for one on a linked machine"
        ))),
    }
}

/// The rooms a call may show, in the stable newest-first order: open
/// rooms first in reverse persisted order (the frontend appends new
/// rooms, so the newest-added leads), then archived ones by `archived`
/// descending, ties by id ascending. Archived-not-retired rooms need
/// `include_archived` or `include_retired`; retired ones need
/// `include_retired`. `rooms` must be in persisted order.
pub(crate) fn visible_ordered(
    rooms: &[Room],
    include_archived: bool,
    include_retired: bool,
) -> Vec<&Room> {
    let mut out: Vec<&Room> = rooms
        .iter()
        .rev()
        .filter(|r| r.archived.is_none())
        .collect();
    let mut archived: Vec<&Room> = rooms
        .iter()
        .filter(|r| match (r.archived, r.retired) {
            (None, _) => false,
            (Some(_), None) => include_archived || include_retired,
            (Some(_), Some(_)) => include_retired,
        })
        .collect();
    archived.sort_by(|a, b| (Reverse(a.archived), &a.id).cmp(&(Reverse(b.archived), &b.id)));
    out.extend(archived);
    out
}

fn effective_limit(limit: Option<u32>) -> usize {
    let n = match limit {
        None | Some(0) => DEFAULT_ROOMS_LIMIT,
        Some(n) => n.min(MAX_ROOMS_LIMIT),
    };
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// One page of `items`: those after the `since` id (exclusive) that
/// pass `keep`, at most `limit`, and whether more follow. The cursor is
/// resolved against all of `items`, before `keep`, so a cursor room that
/// no longer passes the filter still works; an id not among `items` is
/// refused rather than read as "start over".
fn page_after<T>(
    items: Vec<T>,
    id_of: impl Fn(&T) -> &str,
    since: Option<&str>,
    keep: impl Fn(&T) -> bool,
    limit: usize,
) -> VerbResult<(Vec<T>, bool)> {
    let skip = match since {
        None => 0,
        Some(s) => {
            items.iter().position(|i| id_of(i) == s).ok_or_else(|| {
                VerbError::Refused(format!(
                    "since {s:?} names no room in this listing (it may be hidden by the \
                         current filters)"
                ))
            })? + 1
        }
    };
    let mut page: Vec<T> = items
        .into_iter()
        .skip(skip)
        .filter(|i| keep(i))
        .take(limit + 1)
        .collect();
    let has_more = page.len() > limit;
    page.truncate(limit);
    Ok((page, has_more))
}

fn validate_lifecycle(values: &[String]) -> VerbResult<()> {
    for v in values {
        if v != "archived" && v != "unknown" && !KNOWN_PHASES.contains(&v.as_str()) {
            let valid = KNOWN_PHASES
                .iter()
                .map(|p| format!("{p:?}"))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(VerbError::Refused(format!(
                "unknown lifecycle {v:?} — valid values are \"archived\", \"unknown\", {valid}"
            )));
        }
    }
    Ok(())
}

pub(crate) fn lifecycle_of(
    r: &Room,
    mail: &MailContext,
    phases: &BTreeMap<String, HarnessSnapshot>,
) -> String {
    if r.archived.is_some() {
        return "archived".to_owned();
    }
    mail_lead_harness(r, mail.policy, mail.agent_sees_mcp)
        .and_then(|h| phases.get(&h.id))
        .map_or_else(|| "unknown".to_owned(), |s| s.phase.clone())
}

pub(crate) fn lead_ids(rooms: &[&Room], mail: &MailContext) -> Vec<String> {
    rooms
        .iter()
        .filter(|r| r.archived.is_none())
        .filter_map(|r| {
            mail_lead_harness(r, mail.policy, mail.agent_sees_mcp).map(|h| h.id.clone())
        })
        .collect()
}

/// Rooms Skein holds, across every project, newest first and paged.
/// Archived rooms are **hidden by default**: pass `include_archived`
/// to see them (a director checking "did that room land and get
/// archived" after its context was compacted), and `include_retired`
/// for retired history too (it implies archived). `created_by: "me"`
/// narrows to the rooms the *caller's* room created; `lifecycle`
/// keeps only rooms in the named states; `limit`/`since` page (a page
/// reports `has_more`, its last `room_id` is the next `since`);
/// `fields: "summary"` drops the bulky per-room fields.
///
/// The rooms of linked daemons follow the local ones, with qualified ids;
/// the filters and `limit` apply to each daemon on its own.
pub async fn list_rooms(
    state: &AgentApiState,
    caller: &Caller,
    args: &ListRoomsArgs,
    mail: &MailContext,
) -> VerbResult<ListRoomsOut> {
    let db = &state.db;
    if let Some(cb) = args.created_by.as_deref()
        && cb != "me"
    {
        return Err(VerbError::Refused(format!(
            "unknown created_by {cb:?} — the only supported value is \"me\""
        )));
    }
    let lifecycle_filter = args.lifecycle.as_deref().filter(|l| !l.is_empty());
    if let Some(l) = lifecycle_filter {
        validate_lifecycle(l)?;
    }
    let summary = match args.fields.as_deref() {
        None | Some("full") => false,
        Some("summary") => true,
        Some(other) => {
            return Err(VerbError::Refused(format!(
                "unknown fields {other:?} — use \"full\" or \"summary\""
            )));
        }
    };
    let limit = effective_limit(args.limit);
    let cursor = cursor(args.since.as_deref(), &state.daemon_id)?;
    let peers = state.peer_rooms();
    // A foreign cursor is checked before anything is read or asked.
    if let Cursor::Peer { daemon_id, .. } = &cursor {
        find_peer(peers, daemon_id)?;
    }
    let linked = peers.map_or_else(|| Ok(Vec::new()), linked_peers)?;

    let unreadable_rooms = db.unreadable_room_count().map_err(internal)?;
    let query = peers::Query {
        include_archived: args.include_archived,
        include_retired: args.include_retired,
        mine: args.created_by.as_ref().map(|_| caller.room_id.as_str()),
        caller_room: &caller.room_id,
        lifecycle: lifecycle_filter,
        limit,
        summary,
    };
    let (mut out, has_more) = match &cursor {
        Cursor::Local(since) => local_rooms(state, caller, mail, &query, since.as_deref())?,
        Cursor::Peer { .. } => (Vec::new(), false),
    };

    let mut daemons = Vec::with_capacity(linked.len());
    if let Some(peers) = peers {
        let asks = linked.into_iter().map(|peer| {
            let query = &query;
            let cursor = &cursor;
            async move {
                let since = match cursor {
                    Cursor::Local(None) => None,
                    Cursor::Peer { daemon_id, since } if *daemon_id == peer.id => {
                        Some(since.as_str())
                    }
                    _ => {
                        let status = peers::unasked(state, peers, peer)?;
                        return Ok((Vec::new(), status));
                    }
                };
                peers::listing(state, peers, peer, query, since).await
            }
        });
        for answer in join_all(asks).await {
            let (rooms, status) = answer?;
            out.extend(rooms);
            daemons.push(status);
        }
    }

    Ok(ListRoomsOut {
        rooms: out,
        has_more,
        unreadable_rooms,
        daemons,
    })
}

/// The last message a room sent `to_room_id`, as this daemon's mailbox
/// holds it. `from_daemon_id` is `None` for a local room, and `from_room_id`
/// is bare.
fn last_status_from(
    state: &AgentApiState,
    from_daemon_id: Option<&str>,
    from_room_id: &str,
    to_room_id: &str,
) -> VerbResult<Option<LastStatus>> {
    let latest = state
        .db
        .latest_message_from_room(from_daemon_id, from_room_id, to_room_id)
        .map_err(internal)?;
    Ok(latest.map(|m| LastStatus {
        first_line: first_non_empty_line(&m.body),
        created_ms: m.created_ms,
    }))
}

/// This daemon's page.
fn local_rooms(
    state: &AgentApiState,
    caller: &Caller,
    mail: &MailContext,
    query: &peers::Query<'_>,
    since: Option<&str>,
) -> VerbResult<(Vec<RoomSummary>, bool)> {
    let db = &state.db;
    let lifecycle_filter = query.lifecycle;
    let rooms = db.all_rooms().map_err(internal)?;

    let mut visible = visible_ordered(&rooms, query.include_archived, query.include_retired);
    if let Some(mine) = query.mine {
        // A peer's room may have the caller's bare id.
        visible.retain(|r| {
            r.created_by
                .as_ref()
                .is_some_and(|c| c.daemon_id.is_none() && c.room_id == mine)
        });
    }

    // A lifecycle filter needs every visible open room's phase before it
    // can page; without one, only the page's rooms are asked about.
    let mut phases = BTreeMap::new();
    if lifecycle_filter.is_some() {
        phases = harness_snapshots(state, &lead_ids(&visible, mail));
    }
    let (page, has_more) = page_after(
        visible,
        |r| r.id.as_str(),
        since,
        |r| lifecycle_filter.is_none_or(|w| w.contains(&lifecycle_of(r, mail, &phases))),
        query.limit,
    )?;
    if lifecycle_filter.is_none() {
        phases = harness_snapshots(state, &lead_ids(&page, mail));
    }

    let mut out = Vec::with_capacity(page.len());
    for r in page {
        let lead = mail_lead_harness(r, mail.policy, mail.agent_sees_mcp);
        let last_status = last_status_from(state, None, &r.id, &caller.room_id)?;
        let mut row = RoomSummary {
            room_id: r.id.clone(),
            url: state.room_link(&r.id),
            name: r.name.clone(),
            cwd: r.cwd.clone(),
            repo_root: r.repo_root.clone(),
            branch: r.branch.clone(),
            archived: r.archived.is_some(),
            retired: r.retired.is_some(),
            harness_count: Some(r.harnesses.len()),
            created_by: r.created_by.as_ref().map(AgentCreatedBy::from),
            lead_harness_id: lead.map(|h| h.id.clone()),
            base_sha: r.created_by.as_ref().and_then(|c| c.base_sha.clone()),
            prompt_first_line: r
                .created_by
                .as_ref()
                .and_then(|c| c.prompt_first_line.clone()),
            lifecycle: lifecycle_of(r, mail, &phases),
            last_status,
            daemon: None,
            stale: false,
        };
        if query.summary {
            row.summarise();
        }
        out.push(row);
    }

    Ok((out, has_more))
}
