//! Ending queued rows that will not be delivered, each with its notice.
//! Everything here blocks.

use std::collections::{HashMap, HashSet};

use super::super::{Mailbox, SenderInbox, notice};
use super::lanes::LaneKey;
use crate::db::{Database, NoticeTo, OutboxEnd, QueuedRoute};
use crate::peer_ids::qualify;
use crate::review::now_ms;

/// Finished rows are purged once they were created this long ago.
const KEEP_FINISHED_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// What [`end_rows`] did.
#[derive(Debug, Default)]
pub(super) struct Ended {
    /// The lanes that lost a message.
    pub lanes: Vec<LaneKey>,
    /// Some row is still queued: in flight, or it could not be ended.
    pub left: bool,
}

/// Ends one queued row and names the mailbox its notice went to. Does not
/// call [`SenderInbox::changed`]: the caller does, once per batch.
pub(super) fn end_row(
    db: &Database,
    inbox: &dyn SenderInbox,
    row: &QueuedRoute,
    end: OutboxEnd<'_>,
    answered: bool,
) -> Result<Option<Mailbox>, String> {
    let to = inbox.recipient(&row.from_room_id, row.from_harness_id.as_deref())?;
    end_told(db, row, end, answered, to)
}

/// [`end_row`] with the mailbox already looked up.
fn end_told(
    db: &Database,
    row: &QueuedRoute,
    end: OutboxEnd<'_>,
    answered: bool,
    to: Option<Mailbox>,
) -> Result<Option<Mailbox>, String> {
    let code = match end {
        OutboxEnd::Failed { code } => code,
        OutboxEnd::Expired => notice::EXPIRED,
    };
    let address = qualify(&row.to_daemon_id, &row.to_id);
    let body = |maybe| notice::text(&row.id, &address, code, maybe);
    let told = to.as_ref().map(|mailbox| NoticeTo {
        room_id: &mailbox.room_id,
        harness_id: &mailbox.harness_id,
        body: &body,
    });
    let ended = db.end_outbox_message(&row.id, end, answered, told, now_ms())?;
    Ok(to.filter(|_| ended))
}

/// Ends the rows that are not `in_flight`. One that fails stays queued and
/// holds back no other.
pub(super) fn end_rows(
    db: &Database,
    inbox: &dyn SenderInbox,
    rows: Vec<QueuedRoute>,
    end: OutboxEnd<'_>,
    in_flight: &HashSet<String>,
) -> Ended {
    let mut done = Ended::default();
    let mut told = HashSet::new();
    // Each lookup reads every room: one per sender in a batch.
    let mut senders = HashMap::new();
    for row in rows {
        if in_flight.contains(&row.id) {
            done.left = true;
            continue;
        }
        let sender = (row.from_room_id.clone(), row.from_harness_id.clone());
        let to = senders
            .entry(sender)
            .or_insert_with(|| inbox.recipient(&row.from_room_id, row.from_harness_id.as_deref()))
            .clone();
        match to.and_then(|to| end_told(db, &row, end, false, to)) {
            Ok(mailbox) => {
                told.extend(mailbox);
                done.lanes.push(LaneKey {
                    daemon_id: row.to_daemon_id,
                    to_id: row.to_id,
                });
            }
            Err(error) => {
                done.left = true;
                tracing::warn!(message_id = %row.id, %error, "outbox row not ended");
            }
        }
    }
    for mailbox in &told {
        inbox.changed(mailbox);
    }
    done
}

/// Removes old finished rows; a failure waits for the next sweep.
pub(super) fn purge(db: &Database) -> Result<(), String> {
    db.purge_finished_outbox_messages(now_ms() - KEEP_FINISHED_MS)
        .map(drop)
}
