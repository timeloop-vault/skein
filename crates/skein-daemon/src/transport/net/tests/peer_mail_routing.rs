//! Mail between two whole daemons (#1111), in both directions: stored once,
//! in order, across offline spells, lost answers and restarts.

use tokio::sync::oneshot;

use super::peer_mail_support::{Fault, Pair, WAYS, Way};
use super::support_http::eventually;
use crate::db::HarnessMessageRow;
use crate::peer_mail::SendOutcome;

fn bodies(rows: &[HarnessMessageRow]) -> Vec<String> {
    rows.iter().map(|r| r.body.clone()).collect()
}

async fn queue(pair: &Pair, way: Way, n: usize) -> (Vec<String>, Vec<String>) {
    let (mut ids, mut sent) = (Vec::new(), Vec::new());
    for i in 0..n {
        let body = format!("message {i}");
        match pair.send(way, &body).await {
            SendOutcome::Queued { message_id } => ids.push(message_id),
            other => panic!("not queued: {other:?}"),
        }
        sent.push(body);
    }
    (ids, sent)
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_sent_while_offline_arrives_once_and_in_order() {
    for way in WAYS {
        let pair = Pair::linked(None).await;
        pair.pause().await;
        let (ids, mut sent) = queue(&pair, way, 10).await;
        assert_eq!(pair.inbox(way).len(), 0, "{way:?}");
        pair.resume().await;
        // More than one attempt is possible: the acceptor's end can be live
        // before the dialer takes calls. Every one of them was answered.
        for id in &ids {
            assert_eq!(pair.delivered(way, id).await.unanswered, 0, "{way:?}");
        }

        let inbox = pair.inbox(way);
        assert_eq!(bodies(&inbox), sent, "{way:?}");
        for (row, id) in inbox.iter().zip(&ids) {
            assert_eq!(row.id, *id);
            let from = &pair.sender(way).identity.daemon_id;
            assert_eq!(row.from_daemon_id.as_ref(), Some(from));
            assert_eq!(row.sent_ms, Some(pair.outbox(way, id).message.created_ms));
            assert_eq!(row.from_room_id, "s1");
            assert_eq!(row.from_harness_id.as_deref(), Some("h1"));
            assert_eq!(row.from_room_name.as_deref(), Some("sending room"));
            assert_eq!(row.from_harness_name.as_deref(), Some("main"));
        }

        // Another reconnect sends nothing again.
        let attempts = |pair: &Pair| -> Vec<i64> {
            let row = |id: &String| pair.outbox(way, id).attempts;
            ids.iter().map(row).collect()
        };
        let before = attempts(&pair);
        pair.reconnect().await;
        let last = match pair.send(way, "last").await {
            SendOutcome::Delivered { message_id, .. } | SendOutcome::Queued { message_id } => {
                message_id
            }
            other @ SendOutcome::Refused { .. } => panic!("{way:?}: {other:?}"),
        };
        let to = pair.delivered(way, &last).await.recipient;
        assert_eq!(
            (to.room_id.as_deref(), to.harness_id.as_deref()),
            (Some("s1"), Some("h1"))
        );
        sent.push("last".to_owned());
        assert_eq!(bodies(&pair.inbox(way)), sent, "{way:?}");
        assert_eq!(attempts(&pair), before, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_answer_is_resent_and_stored_once() {
    for way in WAYS {
        let (handled, stored) = oneshot::channel();
        let pair = Pair::linked(Some((way, Fault::LoseReply(handled)))).await;
        let sending = tokio::spawn(pair.send(way, "once"));
        assert!(stored.await.unwrap().is_ok(), "{way:?}");
        assert_eq!(pair.inbox(way).len(), 1);
        pair.reconnect().await;
        let SendOutcome::Queued { message_id } = sending.await.unwrap() else {
            panic!("{way:?}: the lost answer was not reported as queued");
        };
        assert!(pair.delivered(way, &message_id).await.attempts >= 2);
        assert_eq!(pair.inbox(way).len(), 1, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resend_that_overtakes_a_slow_first_attempt_leaves_one_row() {
    for way in WAYS {
        let (release, held) = oneshot::channel();
        let (handled, first) = oneshot::channel();
        let pair = Pair::linked(Some((way, Fault::Hold(held, handled)))).await;
        // Waits out the inline deadline.
        let SendOutcome::Queued { message_id } = pair.send(way, "slow").await else {
            panic!("{way:?}: the held attempt answered");
        };
        assert_eq!(pair.delivered(way, &message_id).await.attempts, 2);
        release.send(()).unwrap();
        assert!(first.await.unwrap().is_ok(), "{way:?}: the first attempt");
        assert_eq!(pair.inbox(way).len(), 1, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_mail_survives_a_restart_of_the_sender() {
    for way in WAYS {
        let mut pair = Pair::linked(None).await;
        pair.pause().await;
        let (ids, sent) = queue(&pair, way, 3).await;
        pair.restart_sender(way).await;
        pair.resume().await;
        for id in &ids {
            pair.delivered(way, id).await;
        }
        assert_eq!(bodies(&pair.inbox(way)), sent, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_restarted_before_the_resend_stores_it_once() {
    for way in WAYS {
        let (handled, stored) = oneshot::channel();
        let mut pair = Pair::linked(Some((way, Fault::LoseReply(handled)))).await;
        let sending = tokio::spawn(pair.send(way, "once"));
        assert!(stored.await.unwrap().is_ok(), "{way:?}");
        pair.restart_receiver(way).await;
        pair.reconnect().await;
        let SendOutcome::Queued { message_id } = sending.await.unwrap() else {
            panic!("{way:?}: the lost answer was not reported as queued");
        };
        assert!(pair.delivered(way, &message_id).await.attempts >= 2);
        assert_eq!(pair.inbox(way).len(), 1, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn equal_room_ids_on_both_daemons_stay_apart() {
    let pair = Pair::linked(None).await;
    for way in WAYS {
        let local = HarnessMessageRow {
            id: format!("local {way:?}"),
            room_id: "s2".to_owned(),
            harness_id: "h2".to_owned(),
            from_room_id: "s1".to_owned(),
            body: "local".to_owned(),
            created_ms: crate::review::now_ms(),
            ..Default::default()
        };
        pair.sender(way).db.insert_harness_message(&local).unwrap();
    }
    for way in WAYS {
        pair.send(way, "across").await;
    }
    eventually("both deliveries", || {
        WAYS.iter().all(|way| pair.inbox(*way).len() == 1)
    })
    .await;
    for way in WAYS {
        let db = &pair.sender(way).db;
        // The rate counts: the peer's `s1` is not this daemon's `s1`.
        assert_eq!(db.harness_messages_sent_since("s1", 0).unwrap(), 1);
        assert_eq!(db.outbox_messages_sent_since("s1", 0).unwrap(), 1);
        assert_eq!(db.unread_harness_message_count("s1", "h1").unwrap(), 1);
        assert_eq!(db.unread_harness_message_count("s2", "h2").unwrap(), 1);
        let latest = db
            .latest_message_from_room(None, "s1", "s2")
            .unwrap()
            .unwrap();
        assert_eq!(latest.body, "local");
        let from_peer = pair.inbox(way);
        assert!(from_peer[0].from_daemon_id.is_some());
    }
}
