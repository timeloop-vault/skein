//! The router when the database or an attempt's task fails under it.

use std::time::Duration;

use super::super::SendOutcome;
use super::support::{Act, Rig, message, settle};
use crate::db::OutboxState;

#[tokio::test(start_paused = true)]
async fn a_failed_outbox_read_on_a_live_link_is_tried_again() {
    let rig = Rig::new();
    let router = rig.router();
    let id = rig.queue(&router, "d1", "s1", "a").await;
    rig.sql("ALTER TABLE mail_outbox RENAME TO mail_outbox_away");
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    rig.sql("ALTER TABLE mail_outbox_away RENAME TO mail_outbox");
    assert_eq!(rig.wire.seen().len(), 0);

    // No further signal: only the rescan can find it.
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(rig.wire.delivered_ids(), std::slice::from_ref(&id));
    assert_eq!(rig.row(&id).state, OutboxState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn an_outcome_that_cannot_be_recorded_is_resent_under_the_same_id() {
    let rig = Rig::live("d1");
    rig.sql(
        "CREATE TRIGGER no_delivered BEFORE UPDATE ON mail_outbox \
         WHEN NEW.state = 'delivered' BEGIN SELECT RAISE(FAIL, 'broken'); END",
    );
    let router = rig.router();
    let sent = router.send(message("d1", "s1", "a")).await.unwrap();
    let SendOutcome::Queued { message_id } = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(rig.row(&message_id).state, OutboxState::Queued);
    rig.sql("DROP TRIGGER no_delivered");

    tokio::time::sleep(Duration::from_millis(1100)).await;
    let seen = rig.wire.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|s| s.id == message_id));
    assert_eq!(seen[1].at - seen[0].at, Duration::from_secs(1));
    assert_eq!(rig.row(&message_id).state, OutboxState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn a_panicking_attempt_frees_its_lane_and_answers_queued() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, n| match n {
        0 => Act::Panic,
        _ => Act::Deliver,
    });
    let router = rig.router();
    let sent = router.send(message("d1", "s1", "a")).await;
    let Ok(SendOutcome::Queued { message_id }) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(rig.row(&message_id).state, OutboxState::Queued);

    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(rig.wire.seen().len(), 2);
    assert_eq!(rig.wire.delivered_ids(), std::slice::from_ref(&message_id));
    assert_eq!(rig.row(&message_id).state, OutboxState::Delivered);
}
