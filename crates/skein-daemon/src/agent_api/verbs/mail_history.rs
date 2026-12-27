//! `message_history` (#364): the caller's inbox and its room's sent mail, to
//! this daemon and to linked ones, without marking anything read.

use serde::{Deserialize, Serialize};

use super::mail::{MailPolicy, MailReader, Senders, local_names};
use super::mail_routing::find_room;
use super::mail_send::LinkedDaemon;
use super::{VerbError, VerbResult, internal};
use crate::agent_api::auth::Caller;
use crate::db::{
    Database, HarnessMessageRow, HistoryQuery, HistoryRow, MailOutboxRow, OutboxState,
};
use crate::peer_ids::{Target, is_harness_id, is_room_id, qualify};
use crate::peer_mail::shown_code;

/// `message_history`'s (#364) default and cap on how many rows one call
/// returns. A director paging back through a thread after a compaction
/// reads pages, not a firehose; `limit: 0` is treated as "use the
/// default" rather than refused — an agent-supplied 0 almost always
/// means "no opinion", not "give me nothing".
const DEFAULT_HISTORY_LIMIT: u32 = 100;
const MAX_HISTORY_LIMIT: u32 = 500;

/// `message_history`'s (#364) paging cursor: a JSON number is a
/// millisecond `created_ms` (exclusive), a JSON string is a message id
/// (strictly after that message in `(created_ms, id)` order — see
/// [`Database::harness_message_history`]). Never ambiguous: message ids
/// are UUIDs, never numeric, so `untagged` always picks the right arm.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum HistorySince {
    Ms(i64),
    MessageId(String),
}

/// `message_history`'s (#364) `direction` argument. Defaults to `In` —
/// the same scope `read_messages` has always had — so a caller that
/// never heard of this argument still gets the inbox it expects.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryDirection {
    #[default]
    In,
    Out,
    Both,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct MessageHistoryArgs {
    /// A room id or harness id — only messages exchanged with that
    /// counterpart; `<daemonId>/<id>` is one on a linked daemon. Optional —
    /// default: no filter.
    #[serde(default)]
    pub with: Option<String>,
    #[serde(default)]
    pub since: Option<HistorySince>,
    /// Optional — default and cap: [`DEFAULT_HISTORY_LIMIT`] /
    /// [`MAX_HISTORY_LIMIT`].
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub direction: Option<HistoryDirection>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryMessage {
    pub id: String,
    /// `"inbound"` or `"outbound"` — never both, even for the one row
    /// shape that could read as either (a sibling harness in the
    /// caller's own room mailing the caller): see
    /// [`Database::harness_message_history`] for how that is resolved.
    pub direction: &'static str,
    pub from_room_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_room_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_harness_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_harness_name: Option<String>,
    /// Absent, like `to_harness_id`, only on mail to a linked daemon that has
    /// not resolved the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_room_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_room_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_harness_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_harness_name: Option<String>,
    pub body: String,
    pub created_ms: i64,
    /// When the recipient read this message — for an outbound row, the
    /// signal that the counterpart has seen it; for an inbound row,
    /// whatever an earlier `read_messages` call already left behind.
    /// This call never sets it: `message_history` never marks anything
    /// read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_ms: Option<i64>,
    /// As on [`AgentMessage`]; on mail sent to a linked daemon, the
    /// recipient's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daemon: Option<LinkedDaemon>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_ms: Option<i64>,
    /// The qualified address as given. This and the next three are only on
    /// mail sent to a linked daemon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// `queued`, `delivered`, `failed` or `expired`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivered_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// As on [`AgentMessage`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHistoryOut {
    pub messages: Vec<HistoryMessage>,
    /// Whether more rows exist after the last one returned here — the
    /// signal for forward paging with `since` set to that row's id.
    pub has_more: bool,
}

/// Whether `m` sits in the caller's own inbox — the same scope
/// `read_messages` reads (`room_id`/`harness_id`, the recipient
/// columns). `false` with no harness on the caller, same as
/// `read_messages`'s outright refusal in that case, but this function
/// itself never refuses — [`message_history`] decides what to do with
/// that.
fn is_inbound(
    m: &HarnessMessageRow,
    caller_room_id: &str,
    caller_harness_id: Option<&str>,
) -> bool {
    caller_harness_id.is_some_and(|h| m.room_id == caller_room_id && m.harness_id == h)
}

/// Whether `m` sits in the caller's ROOM's outbox (`from_room_id`, not
/// `from_harness_id` — #364's brief is explicit that outbound scope is
/// per room, covering every harness in it, not only the caller's own).
/// Never a delivery notice. Excludes anything [`is_inbound`] already claims, which is what keeps
/// a sibling harness's message to the caller classified inbound rather
/// than counted twice.
fn is_outbound(
    m: &HarnessMessageRow,
    caller_room_id: &str,
    caller_harness_id: Option<&str>,
) -> bool {
    m.from_daemon_id.is_none()
        && m.notice.is_none()
        && m.from_room_id == caller_room_id
        && !is_inbound(m, caller_room_id, caller_harness_id)
}

/// [`HarnessMessageRow`] → [`HistoryMessage`], enriching both ends the
/// way [`read_messages`] already enriches the sender — `senders` holds one
/// `all_rooms` read shared across a whole page, not refetched per row.
fn render_local(
    m: &HarnessMessageRow,
    senders: &mut Senders<'_>,
    caller_room_id: &str,
    caller_harness_id: Option<&str>,
) -> HistoryMessage {
    let direction = if is_inbound(m, caller_room_id, caller_harness_id) {
        "inbound"
    } else {
        "outbound"
    };

    let from = senders.of(m);

    let recipient_room = find_room(senders.rooms, &m.room_id);
    let to_room_name = recipient_room.map(|r| r.name.clone());
    let to_harness_name = recipient_room
        .and_then(|r| r.harnesses.iter().find(|h| h.id == m.harness_id))
        .map(|h| format!("{} · {}", h.kind, h.name));

    HistoryMessage {
        id: m.id.clone(),
        direction,
        from_room_id: from.room_id,
        from_room_name: from.room_name,
        from_harness_id: from.harness_id,
        from_harness_name: from.harness_name,
        to_room_id: Some(m.room_id.clone()),
        to_room_name,
        to_harness_id: Some(m.harness_id.clone()),
        to_harness_name,
        body: m.body.clone(),
        created_ms: m.created_ms,
        read_ms: m.read_ms,
        daemon: from.daemon,
        sent_ms: from.sent_ms,
        to: None,
        delivery: None,
        delivered_ms: None,
        reason: None,
        notice: m.notice.clone(),
        about_message_id: m.about_message_id.clone(),
    }
}

/// A [`MailOutboxRow`] → [`HistoryMessage`]: what this room sent to a linked
/// daemon, with where it stands.
fn render_sent(row: &MailOutboxRow, senders: &mut Senders<'_>) -> HistoryMessage {
    let m = &row.message;
    let daemon_id = m.to_daemon_id.as_str();
    let (from_room_name, from_harness_name) =
        local_names(senders.rooms, &m.from_room_id, m.from_harness_id.as_deref());
    // The resolved id, else the address itself where its form fits.
    let shown = |resolved: Option<&String>, fits: fn(&str) -> bool| {
        resolved
            .or_else(|| fits(&m.to_id).then_some(&m.to_id))
            .map(|id| qualify(daemon_id, id))
    };
    HistoryMessage {
        id: m.id.clone(),
        direction: "outbound",
        from_room_id: m.from_room_id.clone(),
        from_room_name,
        from_harness_id: m.from_harness_id.clone(),
        from_harness_name,
        to_room_id: shown(row.recipient.room_id.as_ref(), is_room_id),
        to_room_name: row.recipient.room_name.clone(),
        to_harness_id: shown(row.recipient.harness_id.as_ref(), is_harness_id),
        to_harness_name: row.recipient.harness_name.clone(),
        body: m.body.clone(),
        created_ms: m.created_ms,
        read_ms: None,
        daemon: Some(senders.daemon(daemon_id)),
        sent_ms: None,
        to: Some(qualify(daemon_id, &m.to_id)),
        delivery: Some(row.state.as_str()),
        delivered_ms: row.delivered_ms,
        reason: reason(row),
        notice: None,
        about_message_id: None,
    }
}

/// Why a row is not delivered, never in the other daemon's words. A given-up
/// message that had an attempt with no answer may still be in the recipient's
/// mailbox.
fn reason(row: &MailOutboxRow) -> Option<String> {
    const MAYBE: &str = "may have been delivered";
    if row.state == OutboxState::Delivered {
        return None;
    }
    let maybe =
        matches!(row.state, OutboxState::Failed | OutboxState::Expired) && row.unanswered > 0;
    match (row.last_error.as_deref().map(shown_code), maybe) {
        (Some(code), true) => Some(format!("{code}; {MAYBE}")),
        (Some(code), false) => Some(code.to_owned()),
        (None, true) => Some(MAYBE.to_owned()),
        (None, false) => None,
    }
}

/// When the `since` message was stored, if it is in the caller's own mail
/// history: a mailbox row it can see, or one its room sent to a linked daemon.
fn visible_created_ms(db: &Database, caller: &Caller, id: &str) -> VerbResult<i64> {
    let harness = caller.harness_id.as_deref();
    let local = db.harness_message_by_id(id).map_err(internal)?.filter(|m| {
        is_inbound(m, &caller.room_id, harness) || is_outbound(m, &caller.room_id, harness)
    });
    if let Some(m) = local {
        return Ok(m.created_ms);
    }
    db.outbox_message(id)
        .map_err(internal)?
        .filter(|row| row.message.from_room_id == caller.room_id)
        .map(|row| row.message.created_ms)
        .ok_or_else(|| {
            VerbError::Refused(
                "since does not name a message in this room's own mail history".into(),
            )
        })
}

/// A harness's (or, with `direction: "out"`/`"both"`, its whole room's)
/// mail history — filtered by counterpart, bounded by `since`/`limit`,
/// oldest first (#364). Unlike [`read_messages`], this **never** marks
/// anything read: it exists so a director recovering after its own
/// context is compacted can page back through exactly the thread it
/// needs without touching the unread badge that call maintains.
pub fn message_history(
    db: &Database,
    caller: &Caller,
    args: &MessageHistoryArgs,
    policy: MailPolicy,
    reader: MailReader<'_>,
) -> VerbResult<MessageHistoryOut> {
    if !policy.messaging_enabled {
        return Err(VerbError::Refused(
            "the Mail tools are turned off in Skein's Settings".into(),
        ));
    }
    let direction = args.direction.unwrap_or_default();
    let include_inbound = matches!(direction, HistoryDirection::In | HistoryDirection::Both);
    let include_outbound = matches!(direction, HistoryDirection::Out | HistoryDirection::Both);

    if include_inbound && caller.harness_id.is_none() {
        return Err(VerbError::Refused(
            "message_history needs X-Skein-Harness to say which harness's inbox to \
             read — pass direction: \"out\" for the room's own outbox without one"
                .into(),
        ));
    }

    let limit = match args.limit {
        None | Some(0) => DEFAULT_HISTORY_LIMIT,
        Some(n) => n.min(MAX_HISTORY_LIMIT),
    };

    let (after_ms, after_id) = match &args.since {
        None => (None, None),
        Some(HistorySince::Ms(ms)) => (Some(*ms), None),
        Some(HistorySince::MessageId(id)) => {
            let at = visible_created_ms(db, caller, id)?;
            (Some(at), Some(id.as_str()))
        }
    };

    let (with, with_daemon) = match args.with.as_deref() {
        None => (None, None),
        Some(with) => match Target::parse(with.trim(), reader.daemon_id) {
            Ok(Target::Local(id)) => (Some(id), None),
            Ok(Target::Foreign { daemon_id, id }) => (Some(id), Some(daemon_id)),
            Err(code) => {
                return Err(VerbError::Refused(format!(
                    "{code}: `with` is a room or harness id, or <daemonId>/<id> for one on \
                     a linked machine"
                )));
            }
        },
    };

    let rows = db
        .harness_message_history(&HistoryQuery {
            room_id: &caller.room_id,
            harness_id: caller.harness_id.as_deref(),
            inbound: include_inbound,
            outbound: include_outbound,
            with: with.as_deref(),
            with_daemon: with_daemon.as_deref(),
            after_ms,
            after_id,
            limit: limit + 1,
        })
        .map_err(internal)?;

    let has_more = rows.len() > limit as usize;
    let rooms = db.all_rooms().map_err(internal)?;
    let mut senders = Senders::new(&rooms, reader);
    let messages = rows
        .into_iter()
        .take(limit as usize)
        .map(|row| match row {
            HistoryRow::Local(m) => render_local(
                &m,
                &mut senders,
                &caller.room_id,
                caller.harness_id.as_deref(),
            ),
            HistoryRow::Sent(row) => render_sent(&row, &mut senders),
        })
        .collect();

    Ok(MessageHistoryOut { messages, has_more })
}
