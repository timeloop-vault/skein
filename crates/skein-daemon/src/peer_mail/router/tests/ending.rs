//! Mail that will not arrive: expiry, refusal, unlink and the notices.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::super::{SendError, SendOutcome};
use super::support::{Act, Rig, message, settle};
use crate::db::{NewOutboxMessage, OutboxState};
use crate::peer_mail::{Attempt, Mailbox};

/// Past the default sweep interval.
const SWEPT: Duration = Duration::from_secs(61);
/// What a notice says of a message that may have arrived.
const MAYBE: &str = "may have been delivered, but Skein got no confirmation and has stopped trying";

/// The one notice of the harness that sends when none is named.
fn notice(rig: &Rig) -> String {
    let notices = rig.notices("lead");
    assert_eq!(notices.len(), 1, "{notices:?}");
    notices.into_iter().next().unwrap()
}

#[tokio::test(start_paused = true)]
async fn an_expired_message_is_not_sent_when_the_link_comes_up() {
    let rig = Rig::new();
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.expire(&id);
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.wire.seen().len(), 0);
    assert_eq!(rig.row(&id).state, OutboxState::Expired);
    assert_eq!(
        notice(&rig),
        format!(
            "Your message {id} to d1/s1 was not delivered: the 7 days it may wait are over \
             (expired)."
        )
    );
}

#[tokio::test(start_paused = true)]
async fn mail_expires_on_a_link_that_never_comes_up() {
    let rig = Rig::new();
    let router = rig.router();
    router.start();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.expire(&id);
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Expired);
    tokio::time::sleep(SWEPT).await;
    notice(&rig);
    assert_eq!(rig.wire.seen().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_from_the_queue_is_told_and_an_inline_one_is_not() {
    let rig = Rig::new();
    rig.wire
        .script(|_, _| Act::Reply(Attempt::Refused("archived")));
    let router = rig.router();
    let queued = rig.queue(&router, "d1", "s1", "a").await;
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.row(&queued).state, OutboxState::Failed);
    assert_eq!(
        notice(&rig),
        format!(
            "Your message {queued} to d1/s1 was not delivered: the recipient's room is \
             archived (archived)."
        )
    );

    let sent = router.send(message("d1", "s2", "b")).await.unwrap();
    let SendOutcome::Refused { message_id, .. } = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(rig.row(&message_id).state, OutboxState::Failed);
    notice(&rig);
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_attempt_then_refused_may_have_been_delivered() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, n| match n {
        0 => Act::Hang,
        _ => Act::Reply(Attempt::Refused("archived")),
    });
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(rig.row(&id).state, OutboxState::Failed);
    assert!(notice(&rig).contains(MAYBE));
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_attempt_then_expired_may_have_been_delivered() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, _| Act::Hang);
    let router = rig.router();
    let (sent, ()) = tokio::join!(router.send(message("d1", "s1", "a")), async {
        settle().await;
        // In flight: no sweep ends it, however late it is.
        rig.sql("UPDATE mail_outbox SET expires_ms = 1");
        router.start();
        settle().await;
        assert_eq!(rig.notices("lead"), Vec::<String>::new());
    });
    let Ok(SendOutcome::Queued { message_id }) = sent else {
        panic!("{sent:?}");
    };
    settle().await;
    assert_eq!(rig.row(&message_id).state, OutboxState::Expired);
    assert!(notice(&rig).contains(MAYBE));
    assert_eq!(rig.wire.seen().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn unlink_ends_all_but_the_row_in_flight_which_ends_after_its_attempt() {
    let rig = Rig::new();
    rig.wire.script(|_, _| {
        Act::After(
            Duration::from_secs(10),
            Box::new(Act::Reply(Attempt::NotNow("inbox_full".into()))),
        )
    });
    let router = rig.router();
    let flying = rig.queue(&router, "d1", "s1", "a").await;
    let waiting = rig.queue(&router, "d1", "s1", "b").await;
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.wire.seen().len(), 1);
    rig.wire.set_linked("d1", false);
    rig.wire.set_live("d1", false);
    router.wake_unlinked("d1");
    settle().await;
    assert_eq!(rig.row(&waiting).state, OutboxState::Failed);
    assert_eq!(rig.row(&waiting).last_error.as_deref(), Some("unlinked"));
    assert_eq!(rig.row(&flying).state, OutboxState::Queued);

    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(rig.row(&flying).state, OutboxState::Failed);
    let notices = rig.notices("lead");
    assert_eq!(notices.len(), 2);
    assert!(notices.iter().all(|n| {
        n.ends_with("was not delivered: the link to that machine was removed (unlinked).")
    }));
}

#[tokio::test(start_paused = true)]
async fn a_delivery_in_flight_wins_over_unlink_and_expiry() {
    let rig = Rig::new();
    rig.wire
        .script(|_, _| Act::After(Duration::from_secs(10), Box::new(Act::Deliver)));
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.wire.seen().len(), 1);
    rig.expire(&id);
    rig.wire.set_linked("d1", false);
    router.wake_unlinked("d1");
    router.start();
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Delivered);
    assert_eq!(rig.notices("lead"), Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn a_daemon_still_linked_one_way_keeps_its_mail() {
    let rig = Rig::new();
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    router.wake_unlinked("d1");
    router.start();
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Queued);
    assert_eq!(rig.inbox.changed_log(), []);
}

#[tokio::test(start_paused = true)]
async fn a_send_after_an_unlink_stores_nothing() {
    let rig = Rig::new();
    rig.wire.set_linked("d1", false);
    let router = rig.router();
    assert_eq!(
        router.send(message("d1", "s1", "a")).await,
        Err(SendError::NotLinked)
    );
    assert_eq!(
        rig.db.outbox_queued_daemons().unwrap(),
        Vec::<String>::new()
    );
}

#[tokio::test(start_paused = true)]
async fn start_ends_what_an_unlinked_daemon_still_has_queued() {
    let rig = Rig::new();
    let router = rig.router();
    let gone = rig.queue(&router, "d1", "s1", "a").await;
    let kept = rig.queue(&router, "d2", "s1", "b").await;
    drop(router);
    rig.wire.set_linked("d1", false);
    let router = rig.router();
    router.start();
    settle().await;
    assert_eq!(rig.row(&gone).state, OutboxState::Failed);
    assert_eq!(rig.row(&kept).state, OutboxState::Queued);
    notice(&rig);
}

#[tokio::test(start_paused = true)]
async fn a_row_whose_sender_cannot_be_looked_up_is_ended_later() {
    let rig = Rig::new();
    let router = rig.router();
    router.start();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.inbox.broken.store(true, Ordering::SeqCst);
    rig.expire(&id);
    tokio::time::sleep(SWEPT).await;
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.row(&id).state, OutboxState::Queued);
    assert_eq!(rig.wire.seen().len(), 0);

    rig.inbox.broken.store(false, Ordering::SeqCst);
    tokio::time::sleep(SWEPT).await;
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Expired);
    notice(&rig);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_that_cannot_be_told_is_tried_again() {
    let rig = Rig::new();
    rig.wire
        .script(|_, _| Act::Reply(Attempt::Refused("archived")));
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.inbox.broken.store(true, Ordering::SeqCst);
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.row(&id).state, OutboxState::Queued);
    assert_eq!(rig.row(&id).unanswered, 0);

    rig.inbox.broken.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(rig.row(&id).state, OutboxState::Failed);
    assert!(!notice(&rig).contains(MAYBE));
}

#[tokio::test(start_paused = true)]
async fn the_sweep_purges_old_finished_rows() {
    let rig = Rig::new();
    for id in ["old", "waiting"] {
        rig.db
            .insert_outbox_message(&NewOutboxMessage {
                id: id.to_owned(),
                to_daemon_id: "d1".to_owned(),
                to_id: "s1".to_owned(),
                from_room_id: "s0".to_owned(),
                created_ms: 1,
                expires_ms: i64::MAX,
                ..NewOutboxMessage::default()
            })
            .unwrap();
    }
    rig.db.mark_outbox_failed("old", "archived").unwrap();
    let router = rig.router();
    router.start();
    settle().await;
    assert!(rig.db.outbox_message("old").unwrap().is_none());
    assert!(rig.db.outbox_message("waiting").unwrap().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_batch_signals_each_mailbox_once() {
    let rig = Rig::new();
    let router = rig.router();
    for to in ["s1", "s2", "s3"] {
        rig.queue(&router, "d1", to, "a").await;
    }
    rig.wire.set_linked("d1", false);
    router.wake_unlinked("d1");
    settle().await;
    assert_eq!(rig.notices("lead").len(), 3);
    // One sender, one lookup.
    assert_eq!(rig.inbox.recipient_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.inbox.changed_log(),
        [Mailbox {
            room_id: "s0".to_owned(),
            harness_id: "lead".to_owned(),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn mail_is_kept_while_the_link_lookup_fails_and_ended_once_after() {
    let rig = Rig::new();
    let router = rig.router();
    let ids = [
        rig.queue(&router, "d1", "s1", "a").await,
        rig.queue(&router, "d1", "s2", "b").await,
    ];
    drop(router);
    rig.wire.set_linked("d1", false);
    rig.wire.break_lookup(true);
    let before = rig.wire.lookups();
    let router = rig.router();
    router.start();
    tokio::time::sleep(SWEPT * 5).await;
    assert!(
        ids.iter()
            .all(|id| rig.row(id).state == OutboxState::Queued)
    );
    assert_eq!(rig.notices("lead"), Vec::<String>::new());
    // Once at start, then once a sweep.
    assert_eq!(rig.wire.lookups() - before, 6);

    rig.wire.break_lookup(false);
    tokio::time::sleep(SWEPT).await;
    assert!(
        ids.iter()
            .all(|id| rig.row(id).state == OutboxState::Failed)
    );
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.notices("lead").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_notice_that_cannot_be_written_leaves_the_row_queued() {
    let rig = Rig::new();
    let router = rig.router();
    router.start();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.sql(
        "CREATE TRIGGER no_notice BEFORE INSERT ON harness_messages \
         BEGIN SELECT RAISE(FAIL, 'broken'); END",
    );
    rig.expire(&id);
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Queued);
    assert_eq!(rig.notices("lead"), Vec::<String>::new());

    rig.sql("DROP TRIGGER no_notice");
    tokio::time::sleep(SWEPT).await;
    tokio::time::sleep(SWEPT).await;
    assert_eq!(rig.row(&id).state, OutboxState::Expired);
    notice(&rig);
}

#[tokio::test(start_paused = true)]
async fn a_row_that_expired_while_the_router_was_down_is_ended_at_start() {
    let rig = Rig::new();
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    drop(router);
    rig.expire(&id);
    let router = rig.router();
    router.start();
    settle().await;
    assert_eq!(rig.row(&id).state, OutboxState::Expired);
    notice(&rig);
    assert_eq!(rig.wire.seen().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn unlink_during_the_inline_attempt_answers_queued_then_tells_once() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, _| {
        Act::After(
            Duration::from_secs(1),
            Box::new(Act::Reply(Attempt::NotNow("inbox_full".into()))),
        )
    });
    let router = rig.router();
    let (sent, ()) = tokio::join!(router.send(message("d1", "s1", "a")), async {
        settle().await;
        assert_eq!(rig.wire.seen().len(), 1);
        rig.wire.set_linked("d1", false);
        rig.wire.set_live("d1", false);
        router.wake_unlinked("d1");
        settle().await;
        assert_eq!(rig.notices("lead"), Vec::<String>::new());
    });
    let Ok(SendOutcome::Queued { message_id }) = sent else {
        panic!("{sent:?}");
    };
    settle().await;
    assert_eq!(rig.row(&message_id).state, OutboxState::Failed);
    assert!(notice(&rig).contains("(unlinked)"));
    router.start();
    tokio::time::sleep(SWEPT).await;
    notice(&rig);
    assert_eq!(rig.wire.seen().len(), 1);
}
