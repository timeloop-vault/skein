//! `mailDeliver`: storing the mail a linked daemon delivers here
//! (docs/skeind-p3b-design.md, "Store-and-forward mail", Receiver side). The
//! sending daemon comes from the link, never from the payload. A refusal is a
//! bare code: nothing of this daemon's is named in one.

use skein_proto::peer::{PeerCaller, PeerMailDelivered};

use crate::agent_api::verbs::{
    MAX_MESSAGE_BYTES, MAX_UNREAD_MESSAGES, MailContext, MailParties, TargetRefusal,
    find_mail_target, mail_action_payload, record_and_emit,
};
use crate::db::{Database, HarnessMessageRow, PeerMailCaps, PeerMailInsert, Room, action_kind};
use crate::devices::clean_label;
use crate::peer_ids::{is_harness_id, is_message_id, is_room_id, qualify};
use crate::review::now_ms;

#[cfg(test)]
mod tests;

const MAX_NAME_CHARS: usize = 64;

const CAPS: PeerMailCaps = PeerMailCaps {
    unread: MAX_UNREAD_MESSAGES,
    per_minute: 120,
    bytes_per_day: 16 * 1024 * 1024,
};

/// The linked daemon a delivery came from, as this daemon knows it.
#[derive(Clone, Copy)]
pub(crate) struct Origin<'a> {
    pub daemon_id: &'a str,
    /// The locally stored name of it.
    pub label: &'a str,
}

/// The payload of one `mailDeliver`.
#[derive(Clone, Copy)]
pub(crate) struct Delivery<'a> {
    pub message_id: &'a str,
    pub from: &'a PeerCaller,
    pub to: &'a str,
    pub body: &'a str,
    pub sent_ms: i64,
}

fn internal(error: &str) -> &'static str {
    tracing::warn!(%error, "peer mail: delivery failed");
    "internal"
}

fn check_ids(d: &Delivery<'_>) -> Result<(), &'static str> {
    let ok = is_message_id(d.message_id)
        && is_room_id(&d.from.room_id)
        && d.from.harness_id.as_deref().is_none_or(is_harness_id)
        && (is_room_id(d.to) || is_harness_id(d.to));
    if ok { Ok(()) } else { Err("invalid_id") }
}

/// Where a stored message went, with the current names if they still exist.
fn delivered(rooms: &[Room], stored: &HarnessMessageRow) -> PeerMailDelivered {
    let room = rooms.iter().find(|r| r.id == stored.room_id);
    let harness = room.and_then(|r| r.harnesses.iter().find(|h| h.id == stored.harness_id));
    PeerMailDelivered {
        room_id: stored.room_id.clone(),
        room_name: room.map(|r| r.name.clone()),
        harness_id: stored.harness_id.clone(),
        harness_name: harness.map(|h| h.name.clone()),
    }
}

/// Stores one delivery, once per message id. A resend of a stored message is
/// answered with where it went, whatever has changed since. Only a newly
/// stored message is recorded in the recipient's feed and told to `stored`
/// with `(room id, harness id)`. Blocking (sqlite, disk).
///
/// # Errors
/// The code to answer; `internal` for a failure of our own, logged here.
pub(crate) fn receive(
    db: &Database,
    mail: &MailContext,
    origin: Origin<'_>,
    delivery: Delivery<'_>,
    stored: &dyn Fn(&str, &str),
) -> Result<PeerMailDelivered, &'static str> {
    check_ids(&delivery)?;
    if delivery.body.is_empty() || delivery.body.len() > MAX_MESSAGE_BYTES {
        return Err("invalid_body");
    }
    let known = db
        .harness_message_by_id(delivery.message_id)
        .map_err(|e: String| internal(&e))?;
    let rooms = db.all_rooms().map_err(|e: String| internal(&e))?;
    if let Some(known) = known {
        return if known.from_daemon_id.as_deref() == Some(origin.daemon_id) {
            Ok(delivered(&rooms, &known))
        } else {
            Err("duplicate_id")
        };
    }

    if !mail.policy.messaging_enabled {
        return Err("mail_disabled");
    }
    let (room, harness) = find_mail_target(&rooms, delivery.to, mail.policy, mail.agent_sees_mcp)
        .map_err(|refusal| match refusal {
        TargetRefusal::Unknown => "not_found",
        TargetRefusal::Archived(_) => "archived",
        TargetRefusal::Unreadable { .. } | TargetRefusal::NoLead(_) => "cannot_read_mail",
    })?;

    let clean =
        |name: &Option<String>| name.as_deref().and_then(|n| clean_label(n, MAX_NAME_CHARS));
    let row = HarnessMessageRow {
        id: delivery.message_id.to_owned(),
        room_id: room.id.clone(),
        harness_id: harness.id.clone(),
        from_room_id: delivery.from.room_id.clone(),
        from_harness_id: delivery.from.harness_id.clone(),
        body: delivery.body.to_owned(),
        from_daemon_id: Some(origin.daemon_id.to_owned()),
        sent_ms: Some(delivery.sent_ms),
        from_room_name: clean(&delivery.from.room_name),
        from_harness_name: clean(&delivery.from.harness_name),
        ..Default::default()
    };
    let inserted = db
        .store_peer_message(&row, CAPS, now_ms())
        .map_err(|e: String| internal(&e))?;
    let row = match inserted {
        PeerMailInsert::Stored(row) => row,
        PeerMailInsert::AlreadyStored(row) => return Ok(delivered(&rooms, &row)),
        PeerMailInsert::Duplicate => return Err("duplicate_id"),
        PeerMailInsert::InboxFull => return Err("inbox_full"),
        PeerMailInsert::RateLimited => return Err("rate_limited"),
    };

    let sender_room = row.from_room_name.as_deref().unwrap_or(&row.from_room_id);
    let from_room_id = qualify(origin.daemon_id, &row.from_room_id);
    let from_room_name = format!("{sender_room} @ {}", origin.label);
    let from_harness_id = row
        .from_harness_id
        .as_deref()
        .map(|id| qualify(origin.daemon_id, id));
    let payload = mail_action_payload(
        &MailParties {
            message_id: &row.id,
            from_room_id: &from_room_id,
            from_room_name: &from_room_name,
            from_harness_id: from_harness_id.as_deref(),
            from_harness_label: row.from_harness_name.as_deref(),
        },
        room,
        harness,
    );
    record_and_emit(
        db,
        mail.events.as_deref(),
        &harness.id,
        &room.id,
        row.created_ms,
        action_kind::MESSAGE_IN,
        &payload,
        Some(&harness.kind),
    );
    stored(&room.id, &harness.id);
    Ok(delivered(&rooms, &row))
}
