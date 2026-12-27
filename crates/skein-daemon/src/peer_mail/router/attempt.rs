//! One attempt at one queued row, for the sender who waits and for the queue
//! alike. The row is marked before anything is sent, and the outcome is
//! recorded before anyone hears of it.

use std::sync::Arc;
use std::time::Duration;

use skein_proto::peer::{PeerCaller, PeerMailDelivered, PeerRequest};
use tokio::sync::watch;

use super::super::{Attempt, PeerMailTransport};
use crate::db::{Database, MailOutboxRow, OutboxRecipient};
use crate::review::now_ms;

/// What the row says after an attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Recorded {
    Delivered(PeerMailDelivered),
    Failed(&'static str),
    /// Still queued: try again.
    Queued,
    /// It was not queued any more; nothing was sent.
    Gone,
}

/// Runs on the blocking pool.
pub(super) async fn blocking<T: Send + 'static>(
    db: &Arc<Database>,
    f: impl FnOnce(&Database) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let db = Arc::clone(db);
    tokio::task::spawn_blocking(move || f(&db))
        .await
        .map_err(|e| e.to_string())?
}

/// Ends when the router is stopped or dropped.
pub(super) async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stop| *stop).await;
}

fn is_stopped(stop: &watch::Receiver<bool>) -> bool {
    *stop.borrow() || stop.has_changed().is_err()
}

fn request(row: &MailOutboxRow) -> PeerRequest {
    let m = &row.message;
    PeerRequest::MailDeliver {
        message_id: m.id.clone(),
        from: PeerCaller {
            room_id: m.from_room_id.clone(),
            harness_id: m.from_harness_id.clone(),
            room_name: m.from_room_name.clone(),
            harness_name: m.from_harness_name.clone(),
        },
        to: m.to_id.clone(),
        body: m.body.clone(),
        sent_ms: m.created_ms,
    }
}

pub(super) async fn attempt(
    db: &Arc<Database>,
    transport: &Arc<dyn PeerMailTransport>,
    row: MailOutboxRow,
    timeout: Duration,
    mut stop: watch::Receiver<bool>,
) -> Recorded {
    if is_stopped(&stop) {
        return Recorded::Queued;
    }
    let daemon = row.message.to_daemon_id.clone();
    let id = row.message.id.clone();
    let key = id.clone();
    match blocking(db, move |db| db.begin_outbox_attempt(&key)).await {
        Ok(true) => {}
        Ok(false) => return Recorded::Gone,
        Err(error) => {
            tracing::warn!(%daemon, message_id = %id, %error, "outbox attempt not started");
            return Recorded::Queued;
        }
    }
    // A stop from here on leaves the row with the attempt unanswered.
    if is_stopped(&stop) {
        return Recorded::Queued;
    }
    let sending = transport.deliver(&daemon, request(&row), timeout);
    let outcome = tokio::select! {
        biased;
        () = stopped(&mut stop) => return Recorded::Queued,
        outcome = tokio::time::timeout(timeout, sending) => {
            outcome.unwrap_or(Attempt::NoAnswer("outcome_unknown"))
        }
    };
    record(db, &daemon, &id, outcome).await
}

async fn record(db: &Arc<Database>, daemon: &str, id: &str, outcome: Attempt) -> Recorded {
    let key = id.to_owned();
    let (written, recorded) = match outcome {
        Attempt::Delivered(delivered) => {
            let to = OutboxRecipient {
                room_id: Some(delivered.room_id.clone()),
                harness_id: Some(delivered.harness_id.clone()),
                room_name: delivered.room_name.clone(),
                harness_name: delivered.harness_name.clone(),
            };
            tracing::debug!(%daemon, message_id = %id, "mail delivered");
            let written =
                blocking(db, move |db| db.mark_outbox_delivered(&key, now_ms(), &to)).await;
            (written, Recorded::Delivered(delivered))
        }
        Attempt::Refused(code) => {
            tracing::info!(%daemon, message_id = %id, code, "mail refused");
            let written = blocking(db, move |db| db.mark_outbox_failed(&key, code)).await;
            (written, Recorded::Failed(code))
        }
        Attempt::NotNow(code) => {
            tracing::debug!(%daemon, message_id = %id, %code, "mail not delivered yet");
            let written = blocking(db, move |db| db.outbox_attempt_settled(&key, &code)).await;
            (written, Recorded::Queued)
        }
        Attempt::NoAnswer(code) => {
            tracing::debug!(%daemon, message_id = %id, code, "mail attempt unanswered");
            let written = blocking(db, move |db| db.outbox_attempt_unanswered(&key, code)).await;
            (written, Recorded::Queued)
        }
    };
    match written {
        Ok(_) => recorded,
        // The row is still queued; the receiver dedupes the resend.
        Err(error) => {
            tracing::warn!(%daemon, message_id = %id, %error, "outbox outcome not recorded");
            Recorded::Queued
        }
    }
}
