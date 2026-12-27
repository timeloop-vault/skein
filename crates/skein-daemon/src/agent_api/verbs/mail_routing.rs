//! Mail plumbing shared by the mailbox verbs and the room/harness verbs that
//! send mail: resolving a recipient, refusing sends, recording and emitting.

use super::mail::{AgentSeesMcp, MailPolicy};
use super::{VerbError, VerbResult};
use crate::agent_api::auth::Caller;
use crate::db::{Database, Harness, HarnessMessageRow, Room};

/// Why nobody can be mailed at a `to`.
pub(crate) enum TargetRefusal<'a> {
    /// `to` named this room, or a harness in it.
    Archived(&'a Room),
    /// The harness `to` named cannot read mail.
    Unreadable {
        harness: &'a Harness,
        reason: String,
    },
    /// No harness of the room `to` named can read mail.
    NoLead(&'a Room),
    Unknown,
}

/// The `(room, harness)` mail for `to` goes to: a harness id first,
/// searched across every room, then a room id resolved to its lead
/// harness.
pub(crate) fn find_mail_target<'a>(
    rooms: &'a [Room],
    to: &str,
    policy: MailPolicy,
    agent_sees_mcp: AgentSeesMcp,
) -> Result<(&'a Room, &'a Harness), TargetRefusal<'a>> {
    for room in rooms {
        if let Some(h) = room.harnesses.iter().find(|h| h.id == to) {
            if room.archived.is_some() {
                return Err(TargetRefusal::Archived(room));
            }
            return match mail_refusal(h, policy, room.cwd.as_deref(), agent_sees_mcp) {
                None => Ok((room, h)),
                Some(reason) => Err(TargetRefusal::Unreadable { harness: h, reason }),
            };
        }
    }

    let Some(room) = rooms.iter().find(|r| r.id == to) else {
        return Err(TargetRefusal::Unknown);
    };
    if room.archived.is_some() {
        return Err(TargetRefusal::Archived(room));
    }
    match mail_lead_harness(room, policy, agent_sees_mcp) {
        Some(h) => Ok((room, h)),
        None => Err(TargetRefusal::NoLead(room)),
    }
}

/// [`find_mail_target`] with a refusal in the verbs' words. Takes the room
/// list rather than a `Database` so `send_message` can reuse the one
/// `all_rooms` read for the sender's own name too (#329).
pub(super) fn resolve_mail_target(
    rooms: &[Room],
    to: &str,
    policy: MailPolicy,
    agent_sees_mcp: AgentSeesMcp,
) -> VerbResult<(Room, Harness)> {
    match find_mail_target(rooms, to, policy, agent_sees_mcp) {
        Ok((room, h)) => Ok((room.clone(), h.clone())),
        Err(TargetRefusal::Archived(room)) => Err(VerbError::Refused(format!(
            "{} is archived and cannot receive messages",
            room.name
        ))),
        Err(TargetRefusal::Unreadable { harness, reason }) => Err(VerbError::Refused(format!(
            "{} cannot read messages: {reason}",
            harness.name
        ))),
        Err(TargetRefusal::NoLead(room)) => Err(VerbError::Refused(format!(
            "{} has no harness that can read messages",
            room.name
        ))),
        Err(TargetRefusal::Unknown) => {
            Err(VerbError::NotFound(format!("no harness or room {to:?}")))
        }
    }
}

/// Why `h` cannot read mail right now, or `None` when it can.
pub(super) fn mail_refusal(
    h: &Harness,
    policy: MailPolicy,
    cwd: Option<&str>,
    agent_sees_mcp: AgentSeesMcp,
) -> Option<String> {
    mail_refusal_for(&h.kind, h.agent.as_deref(), cwd, policy, agent_sees_mcp)
}

/// The core of [`mail_refusal`], over a bare `(kind, agent)` pair rather
/// than a `Harness` — [`create_room`] (#330) needs the identical rule
/// applied to a harness that does not exist yet: the prompt-messaging
/// check has to run *before* the room (and so the harness row) is
/// created, using the kind/agent the daemon resolved.
pub(super) fn mail_refusal_for(
    kind: &str,
    agent: Option<&str>,
    cwd: Option<&str>,
    policy: MailPolicy,
    agent_sees_mcp: AgentSeesMcp,
) -> Option<String> {
    let injected = match kind {
        "claude" => policy.claude_injected,
        "opencode" => policy.opencode_injected,
        "hermes" => policy.hermes_injected,
        _ => {
            return Some(format!(
                "{kind} harnesses have no MCP connection to receive messages on"
            ));
        }
    };
    if !injected {
        return Some(format!(
            "config injection for {kind} is turned off in Settings, so it cannot see \
             the messaging tool"
        ));
    }
    if let (Some(agent), Some(cwd)) = (agent, cwd)
        && !agent_sees_mcp(kind, agent, cwd)
    {
        return Some(format!(
            "the agent {agent:?} this harness runs hides MCP tools behind its \
                 own tool allowlist"
        ));
    }
    None
}

/// The first harness in room order that can read mail — "lead" in the
/// sense that resolving a room id has to name someone concrete.
pub(crate) fn mail_lead_harness(
    room: &Room,
    policy: MailPolicy,
    agent_sees_mcp: AgentSeesMcp,
) -> Option<&Harness> {
    room.harnesses
        .iter()
        .find(|h| mail_refusal(h, policy, room.cwd.as_deref(), agent_sees_mcp).is_none())
}

/// The room named `room_id`, if it still exists. Shared by
/// `read_messages`'s per-message sender enrichment and `unread_mail`'s
/// room-name summary (#329) — both look up a mailbox row's `from_room_id`
/// the same way.
pub(super) fn find_room<'a>(rooms: &'a [Room], room_id: &str) -> Option<&'a Room> {
    rooms.iter().find(|r| r.id == room_id)
}

/// The sending side of a mail `harness_actions` row.
pub(crate) struct MailParties<'a> {
    pub message_id: &'a str,
    pub from_room_id: &'a str,
    pub from_room_name: &'a str,
    pub from_harness_id: Option<&'a str>,
    pub from_harness_label: Option<&'a str>,
}

/// The receiving side of a mail `harness_actions` row on a linked daemon,
/// with what is known of it when the row is written.
pub(super) struct ForeignRecipient<'a> {
    pub room_id: Option<&'a str>,
    pub room_name: &'a str,
    pub harness_id: Option<&'a str>,
    pub harness_label: Option<&'a str>,
}

/// The payload of a `message_in` / `message_out` row. No body.
pub(crate) fn mail_action_payload(
    from: &MailParties<'_>,
    to_room: &Room,
    to_harness: &Harness,
) -> String {
    let label = format!("{} · {}", to_harness.kind, to_harness.name);
    payload_of(
        from,
        &ForeignRecipient {
            room_id: Some(&to_room.id),
            room_name: &to_room.name,
            harness_id: Some(&to_harness.id),
            harness_label: Some(&label),
        },
    )
}

fn payload_of(from: &MailParties<'_>, to: &ForeignRecipient<'_>) -> String {
    serde_json::json!({
        "message_id": from.message_id,
        "from_room_id": from.from_room_id,
        "from_room_name": from.from_room_name,
        "from_harness_id": from.from_harness_id,
        "from_harness_label": from.from_harness_label,
        "to_room_id": to.room_id,
        "to_room_name": to.room_name,
        "to_harness_id": to.harness_id,
        "to_harness_label": to.harness_label,
    })
    .to_string()
}

/// The sending harness of `caller`, as the rows name it.
struct Sender<'a> {
    room_name: String,
    harness_label: Option<String>,
    harness_kind: Option<&'a str>,
}

fn sender_of<'a>(rooms: &'a [Room], caller: &Caller) -> Sender<'a> {
    let room = find_room(rooms, &caller.room_id);
    let harness = caller
        .harness_id
        .as_deref()
        .and_then(|hid| room.and_then(|r| r.harnesses.iter().find(|h| h.id == hid)));
    Sender {
        room_name: room.map_or_else(|| caller.room_id.clone(), |r| r.name.clone()),
        harness_label: harness.map(|h| format!("{} · {}", h.kind, h.name)),
        harness_kind: harness.map(|h| h.kind.as_str()),
    }
}

impl Sender<'_> {
    fn parties<'a>(&'a self, caller: &'a Caller, message_id: &'a str) -> MailParties<'a> {
        MailParties {
            message_id,
            from_room_id: &caller.room_id,
            from_room_name: &self.room_name,
            from_harness_id: caller.harness_id.as_deref(),
            from_harness_label: self.harness_label.as_deref(),
        }
    }
}

/// The one `message_out` row of a send to a linked daemon; its `message_in`
/// is the receiver's to write.
pub(super) fn record_foreign_send(
    db: &Database,
    events: Option<&dyn crate::event_sink::EventSink>,
    rooms: &[Room],
    caller: &Caller,
    message_id: &str,
    to: &ForeignRecipient<'_>,
    sent_ms: i64,
) {
    let sender = sender_of(rooms, caller);
    record_and_emit(
        db,
        events,
        caller.harness_id.as_deref().unwrap_or(""),
        &caller.room_id,
        sent_ms,
        crate::db::action_kind::MESSAGE_OUT,
        &payload_of(&sender.parties(caller, message_id), to),
        sender.harness_kind,
    );
}

/// Record the two `harness_actions` rows a successful `send_message`
/// leaves behind (#329): `message_in` for the recipient, `message_out`
/// for the sender, same timestamp, same payload — everything a feed row
/// needs to say who talked to whom, and nothing a mailbox reply needs
/// hidden (no body).
pub(super) fn record_mail_actions(
    db: &Database,
    events: Option<&dyn crate::event_sink::EventSink>,
    rooms: &[Room],
    caller: &Caller,
    to_room: &Room,
    to_harness: &Harness,
    message: &HarnessMessageRow,
) {
    let sender = sender_of(rooms, caller);
    let payload = mail_action_payload(&sender.parties(caller, &message.id), to_room, to_harness);

    record_and_emit(
        db,
        events,
        &to_harness.id,
        &to_room.id,
        message.created_ms,
        crate::db::action_kind::MESSAGE_IN,
        &payload,
        Some(&to_harness.kind),
    );
    record_and_emit(
        db,
        events,
        caller.harness_id.as_deref().unwrap_or(""),
        &caller.room_id,
        message.created_ms,
        crate::db::action_kind::MESSAGE_OUT,
        &payload,
        sender.harness_kind,
    );
}

/// Insert one `harness_actions` row and, when a Tauri runtime is
/// attached, broadcast it live the same way every other adapter does
/// (`harness_action_event::emit`). A write that fails is logged and
/// dropped — the mailbox write it is describing already succeeded, and
/// a missing feed row is recoverable, unlike a lost message.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_and_emit(
    db: &Database,
    events: Option<&dyn crate::event_sink::EventSink>,
    harness_id: &str,
    room_id: &str,
    timestamp_ms: i64,
    kind: &str,
    payload: &str,
    harness_kind: Option<&str>,
) {
    match db.record_harness_action(
        harness_id,
        room_id,
        timestamp_ms,
        kind,
        payload,
        None,
        harness_kind,
    ) {
        Ok(None) => {}
        Ok(Some(id)) => {
            if let Some(events) = events {
                crate::harness_action_event::emit(
                    events,
                    id,
                    harness_id,
                    room_id,
                    timestamp_ms,
                    kind,
                    payload,
                    None,
                    harness_kind,
                );
            }
        }
        Err(e) => {
            tracing::warn!(harness_id, room_id, kind, error = %e,
                "agent_api: failed to record a mailbox harness_actions row");
        }
    }
}
