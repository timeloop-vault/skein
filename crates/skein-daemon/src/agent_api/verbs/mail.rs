//! The mailbox verbs (#327): send and read messages between harnesses, and the
//! unread and status summaries. History is in `mail_history`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::mail_routing::{find_room, record_mail_actions, resolve_mail_target};
use super::mail_send::LinkedDaemon;
use super::shared::{MAX_MESSAGE_BYTES, MAX_UNREAD_MESSAGES, SEND_RATE};
use super::{VerbError, VerbResult, internal};
use crate::agent_api::auth::Caller;
use crate::db::{Database, HarnessMessageRow, LocalInsert, Room};
use crate::peer_ids::qualify;
use crate::peer_mail::PeerDirectory;
use crate::review::now_ms;

/// Whether the named agent, run as `kind` in `cwd`, would see Skein's
/// review MCP tools at all — and, by extension, this mailbox's own
/// tools, since they ride the same connection. A plain function
/// pointer rather than a boxed closure: the real implementation
/// (`crate::agents::agent_sees_mcp`) needs no captures, so the mail
/// verbs pay no lifetime parameter for a seam that exists purely so
/// tests can drive both answers without agent files on disk.
pub type AgentSeesMcp = fn(kind: &str, agent: &str, cwd: &str) -> bool;

/// The parts of the user's spawn settings the mailbox verbs need to
/// decide anything, passed in rather than read from live state (#327).
/// A plain `Copy` value keeps `send_message`/`read_messages` testable
/// with no settings file and no Tauri runtime; the MCP and HTTP call
/// sites build one from the live `SpawnSettings` on every request.
// Independent on/off settings read separately, not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailPolicy {
    pub messaging_enabled: bool,
    pub claude_injected: bool,
    pub opencode_injected: bool,
    /// #625: Hermes reads mail through the MCP entry in Skein's profile.
    pub hermes_injected: bool,
}

impl MailPolicy {
    /// Every reachable kind, messaging on — a fresh install's defaults,
    /// and what a test reaches for when the case under test isn't about
    /// the policy at all. Production builds one from the live
    /// `SpawnSettings` instead (`http::mail_context`), so this is
    /// test-only.
    #[cfg(test)]
    pub fn permissive() -> Self {
        Self {
            messaging_enabled: true,
            claude_injected: true,
            opencode_injected: true,
            hermes_injected: true,
        }
    }
}

/// [`MailPolicy`] plus the disk-lookup seam, bundled for the MCP and
/// HTTP layers that carry both from one request to `call_tool`.
///
/// `events` (#329) is the sink for the `message_in`/`message_out`
/// `harness_actions` rows `send_message` writes — `None` in a unit
/// test (no Tauri runtime) or when the agent API's own `AgentApiState`
/// has none (`for_test`), in which case the rows still get written,
/// only the live broadcast is skipped, same as every other emit in
/// this codebase. No `Copy`: a shared sink is a handle, not a value.
#[derive(Clone)]
pub struct MailContext {
    pub policy: MailPolicy,
    pub agent_sees_mcp: AgentSeesMcp,
    pub events: Option<crate::event_sink::SharedEventSink>,
}

impl MailContext {
    /// The same defaults as [`MailPolicy::permissive`], for tests that
    /// have no opinion on messaging at all.
    #[cfg(test)]
    pub fn permissive() -> Self {
        Self {
            policy: MailPolicy::permissive(),
            agent_sees_mcp: |_, _, _| true,
            events: None,
        }
    }
}

/// What reading mail needs to know about linked daemons.
#[derive(Clone, Copy)]
pub struct MailReader<'a> {
    /// This daemon's id: qualified with it, an id is a local one.
    pub daemon_id: &'a str,
    /// Where a linked daemon's stored name comes from; `None` in a unit test.
    pub directory: Option<&'a PeerDirectory>,
}

impl MailReader<'_> {
    #[cfg(test)]
    pub fn unlinked() -> Self {
        Self {
            daemon_id: "test-daemon",
            directory: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SendMessageArgs {
    /// A harness id (searched across every room) or a room id, resolved
    /// at send time to that room's lead harness. `<daemonId>/<id>` is one
    /// on a linked daemon.
    pub to: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageOut {
    pub message_id: String,
    pub to_room_id: String,
    pub to_harness_id: String,
    pub to_room_name: String,
    pub to_harness_name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ReadMessagesArgs {
    /// Return the whole history, oldest first, instead of only what is
    /// unread. Still marks anything unread as read.
    #[serde(default)]
    pub include_read: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub from_room_id: String,
    /// `None` when the sending room no longer exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_room_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_harness_id: Option<String>,
    /// `None` when the sender had no `X-Skein-Harness`, or its room or
    /// that harness no longer exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_harness_name: Option<String>,
    pub body: String,
    pub created_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_ms: Option<i64>,
    /// The linked daemon that sent it; with `sent_ms`, absent for local mail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daemon: Option<LinkedDaemon>,
    /// When it was sent, by the sender's clock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_ms: Option<i64>,
    /// Set on a delivery notice Skein wrote about this room's own mail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// The message the notice is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadMessagesOut {
    pub messages: Vec<AgentMessage>,
    /// How many of `messages` were unread before this call and just got
    /// marked — the signal the MCP/HTTP layer uses to decide whether to
    /// fire `skein://mail-changed`, without re-deriving it from the
    /// list (a message already read before `include_read` asked for
    /// history must not count again).
    pub newly_marked_read: usize,
}

/// What every send checks, wherever it goes: the Mail group and the body.
pub(super) fn check_message(policy: MailPolicy, body: &str) -> VerbResult<()> {
    if !policy.messaging_enabled {
        return Err(VerbError::Refused(
            "the Mail tools are turned off in Skein's Settings".into(),
        ));
    }
    if body.is_empty() {
        return Err(VerbError::Refused("a message needs a body".into()));
    }
    if body.len() > MAX_MESSAGE_BYTES {
        return Err(VerbError::Refused(format!(
            "a message body is capped at {MAX_MESSAGE_BYTES} bytes; this one is {} bytes",
            body.len()
        )));
    }
    Ok(())
}

/// Why `sent` messages in the window allow no more.
pub(super) fn rate_words(sent: i64) -> String {
    format!(
        "this room has sent {sent} messages in the last minute (cap {})",
        SEND_RATE.limit
    )
}

/// Send a message to another harness's mailbox.
///
/// `X-Skein-Harness` is attribution here exactly as it is everywhere
/// else in this API (#213): addressing a harness inside a room is
/// routing, not a security boundary, so any harness in any room may
/// send to any other. The lead harness is resolved *now*, not read
/// later, so the stored row names a concrete recipient rather than a
/// room whose lead harness might change before anyone reads it.
///
/// This is the local send; [`super::send_message_routed`] is the entry that
/// also reaches linked daemons.
///
/// On success, also records one `message_in` `harness_actions` row for
/// the recipient and one `message_out` row for the sender (#329) — the
/// Live Context feed's only way to show who talked to whom, since a
/// mailbox write touches nothing a harness's own transcript tail would
/// ever see. Neither carries the message body. A failure to record either row is
/// logged and swallowed — the send itself already succeeded.
pub fn send_message(
    db: &Database,
    caller: &Caller,
    args: &SendMessageArgs,
    policy: MailPolicy,
    agent_sees_mcp: AgentSeesMcp,
    events: Option<&dyn crate::event_sink::EventSink>,
) -> VerbResult<SendMessageOut> {
    check_message(policy, &args.body)?;
    let to = args.to.trim();
    if to.is_empty() {
        return Err(VerbError::Refused("send_message needs a to".into()));
    }

    let rooms = db.all_rooms().map_err(internal)?;
    let (room, harness) = resolve_mail_target(&rooms, to, policy, agent_sees_mcp)?;

    let row = HarnessMessageRow {
        id: uuid::Uuid::new_v4().to_string(),
        room_id: room.id.clone(),
        harness_id: harness.id.clone(),
        from_room_id: caller.room_id.clone(),
        from_harness_id: caller.harness_id.clone(),
        body: args.body.clone(),
        created_ms: now_ms(),
        ..Default::default()
    };
    match db
        .insert_local_message_capped(&row, SEND_RATE, MAX_UNREAD_MESSAGES)
        .map_err(internal)?
    {
        LocalInsert::Stored => {}
        LocalInsert::RateLimited(sent) => {
            return Err(VerbError::Refused(format!(
                "rate limit: {}",
                rate_words(sent)
            )));
        }
        LocalInsert::InboxFull(unread) => {
            return Err(VerbError::Refused(format!(
                "{} already has {unread} unread messages (cap {MAX_UNREAD_MESSAGES}); \
                 it needs to read before it can receive more",
                harness.name
            )));
        }
    }

    record_mail_actions(db, events, &rooms, caller, &room, &harness, &row);

    Ok(SendMessageOut {
        message_id: row.id,
        to_room_id: room.id,
        to_harness_id: harness.id,
        to_room_name: room.name,
        to_harness_name: harness.name,
    })
}

/// Every unread message for the calling harness, oldest first — or, with
/// `include_read`, the whole history. Marks the unread ones read.
pub fn read_messages(
    db: &Database,
    caller: &Caller,
    args: &ReadMessagesArgs,
    policy: MailPolicy,
    reader: MailReader<'_>,
) -> VerbResult<ReadMessagesOut> {
    if !policy.messaging_enabled {
        return Err(VerbError::Refused(
            "the Mail tools are turned off in Skein's Settings".into(),
        ));
    }
    let Some(harness_id) = caller.harness_id.as_deref() else {
        return Err(VerbError::Refused(
            "read_messages needs X-Skein-Harness to say which harness is asking".into(),
        ));
    };
    let include_read = args.include_read.unwrap_or(false);
    let rows = if include_read {
        db.all_harness_messages(&caller.room_id, harness_id)
    } else {
        db.unread_harness_messages(&caller.room_id, harness_id)
    }
    .map_err(internal)?;

    let now = now_ms();
    let mut to_mark = Vec::new();
    let rooms = db.all_rooms().map_err(internal)?;
    let mut senders = Senders::new(&rooms, reader);
    let messages: Vec<AgentMessage> = rows
        .into_iter()
        .map(|m| {
            let read_ms = if let Some(r) = m.read_ms {
                Some(r)
            } else {
                to_mark.push(m.id.clone());
                Some(now)
            };
            let from = senders.of(&m);
            AgentMessage {
                id: m.id,
                from_room_id: from.room_id,
                from_room_name: from.room_name,
                from_harness_id: from.harness_id,
                from_harness_name: from.harness_name,
                body: m.body,
                created_ms: m.created_ms,
                read_ms,
                daemon: from.daemon,
                sent_ms: from.sent_ms,
                notice: m.notice,
                about_message_id: m.about_message_id,
            }
        })
        .collect();

    if !to_mark.is_empty() {
        db.mark_harness_messages_read(&to_mark, now)
            .map_err(internal)?;
    }

    Ok(ReadMessagesOut {
        newly_marked_read: to_mark.len(),
        messages,
    })
}

/// `(room name, harness label)` of the sender: live for a local one, the
/// stored snapshot for a peer's, whose room id can equal a local one.
fn sender_names(m: &HarnessMessageRow, rooms: &[Room]) -> (Option<String>, Option<String>) {
    if m.from_daemon_id.is_some() {
        return (m.from_room_name.clone(), m.from_harness_name.clone());
    }
    local_names(rooms, &m.from_room_id, m.from_harness_id.as_deref())
}

/// The live `(room name, harness label)` of a local room and harness.
pub(super) fn local_names(
    rooms: &[Room],
    room_id: &str,
    harness_id: Option<&str>,
) -> (Option<String>, Option<String>) {
    let room = find_room(rooms, room_id);
    let harness_name = harness_id.and_then(|hid| {
        room.and_then(|r| r.harnesses.iter().find(|h| h.id == hid))
            .map(|h| format!("{} · {}", h.kind, h.name))
    });
    (room.map(|r| r.name.clone()), harness_name)
}

/// The sender of one row, as an agent is shown it.
pub(super) struct Sender {
    pub room_id: String,
    pub room_name: Option<String>,
    pub harness_id: Option<String>,
    pub harness_name: Option<String>,
    pub daemon: Option<LinkedDaemon>,
    pub sent_ms: Option<i64>,
}

/// [`Sender`]s for a page of rows. A linked daemon's ids are qualified and
/// never looked up here; its stored name is read once per page.
pub(super) struct Senders<'a> {
    pub rooms: &'a [Room],
    reader: MailReader<'a>,
    host_names: HashMap<String, Option<String>>,
}

impl<'a> Senders<'a> {
    pub(super) fn new(rooms: &'a [Room], reader: MailReader<'a>) -> Self {
        Self {
            rooms,
            reader,
            host_names: HashMap::new(),
        }
    }

    /// A linked daemon with its stored name.
    pub(super) fn daemon(&mut self, daemon_id: &str) -> LinkedDaemon {
        let directory = self.reader.directory;
        let host_name = self
            .host_names
            .entry(daemon_id.to_owned())
            .or_insert_with(|| directory.and_then(|d| d.host_name(daemon_id)))
            .clone();
        LinkedDaemon {
            id: daemon_id.to_owned(),
            host_name,
        }
    }

    pub(super) fn of(&mut self, m: &HarnessMessageRow) -> Sender {
        let (room_name, harness_name) = sender_names(m, self.rooms);
        let Some(daemon_id) = m.from_daemon_id.as_deref() else {
            return Sender {
                room_id: m.from_room_id.clone(),
                room_name,
                harness_id: m.from_harness_id.clone(),
                harness_name,
                daemon: None,
                sent_ms: None,
            };
        };
        Sender {
            room_id: qualify(daemon_id, &m.from_room_id),
            room_name,
            harness_id: m.from_harness_id.as_deref().map(|h| qualify(daemon_id, h)),
            harness_name,
            daemon: Some(self.daemon(daemon_id)),
            sent_ms: m.sent_ms,
        }
    }
}

/// A harness's unread-mail summary (#329) — how many, and which rooms
/// they're from, for a badge that has to answer both without reading
/// (`read_messages` marks read, which this must never do).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailUnread {
    pub count: i64,
    /// Distinct sender names, first-seen order (oldest unread message
    /// first): the room's name, or for mail from a linked daemon what the
    /// caller's lookup calls that machine. The nudge is pasted into a
    /// harness, so its lookup is [`unnamed_peer`]; only the badge shows a
    /// stored label. A local room that no longer exists falls back to its id rather than being dropped — the
    /// same "over-report rather than hide" call review baselines make (#221).
    pub from_room_names: Vec<String>,
    /// How many of `count` are delivery notices, which name no sender.
    #[serde(skip)]
    pub notices: i64,
}

impl MailUnread {
    /// The badge's form: notices get one entry at the end of the names, so
    /// the client needs no new field. Never for the nudge, which words them
    /// itself.
    #[must_use]
    pub fn for_badge(mut self) -> Self {
        match self.notices {
            0 => {}
            1 => self
                .from_room_names
                .push("Skein (delivery notice)".to_owned()),
            _ => self
                .from_room_names
                .push("Skein (delivery notices)".to_owned()),
        }
        self
    }
}

/// Pure derivation over already-fetched rows, so it's testable with no
/// `Database` and reusable by both the Tauri command (`mail_unread`,
/// #329) and, if ever needed, a verb. Never marks anything read — the
/// caller must fetch `messages` with `unread_harness_messages`, not
/// `all_harness_messages`. `peer_name` names a linked daemon by its id.
pub fn unread_mail(
    messages: &[HarnessMessageRow],
    rooms: &[Room],
    peer_name: &dyn Fn(&str) -> String,
) -> MailUnread {
    let mut from_room_names = Vec::new();
    let mut named_peers = Vec::new();
    let mut notices = 0;
    for m in messages {
        if m.notice.is_some() {
            notices += 1;
            continue;
        }
        let name = if let Some(daemon_id) = m.from_daemon_id.as_deref() {
            if named_peers.contains(&daemon_id) {
                continue;
            }
            named_peers.push(daemon_id);
            peer_name(daemon_id)
        } else {
            sender_names(m, rooms)
                .0
                .unwrap_or_else(|| m.from_room_id.clone())
        };
        if !from_room_names.contains(&name) {
            from_room_names.push(name);
        }
    }
    MailUnread {
        count: i64::try_from(messages.len()).unwrap_or(i64::MAX),
        from_room_names,
        notices,
    }
}

/// A room's newest `status:` mail (#492): what the Control Center shows.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastStatusDto {
    pub room_id: String,
    pub body: String,
    pub created_ms: i64,
}

/// The newest `status:` message each room has sent, one entry per room
/// that has sent any (backs the `mail_last_status_by_room` command).
pub fn last_status_by_room_impl(db: &Database) -> Result<Vec<LastStatusDto>, String> {
    Ok(db
        .latest_status_by_room()?
        .into_iter()
        .map(|(room_id, body, created_ms)| LastStatusDto {
            room_id,
            body,
            created_ms,
        })
        .collect())
}

/// The nudge's name for every linked daemon: a stored label can come from
/// that machine, so none of it is pasted into a harness.
pub fn unnamed_peer(_daemon_id: &str) -> String {
    "another machine".to_owned()
}

/// How much unread mail a harness has (backs the `mail_unread` command and
/// the nudge): fetches the two row sets, then derives via [`unread_mail`].
pub fn unread_mail_impl(
    db: &Database,
    room_id: &str,
    harness_id: &str,
    peer_name: &dyn Fn(&str) -> String,
) -> Result<MailUnread, String> {
    let messages = db.unread_harness_messages(room_id, harness_id)?;
    let rooms = db.all_rooms()?;
    Ok(unread_mail(&messages, &rooms, peer_name))
}
