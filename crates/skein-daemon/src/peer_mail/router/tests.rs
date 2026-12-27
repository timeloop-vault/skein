//! The router over a scripted transport and a real database.

use std::time::Duration;

use super::{MailRouter, SendError, SendOutcome, Timings};
use crate::db::OutboxState;
use crate::peer_mail::Attempt;

mod caps;
mod ending;
mod failures;
mod race;
mod support;

use support::{Act, Rig, delivered, message, settle};

#[tokio::test(start_paused = true)]
async fn offline_mail_waits_for_the_live_signal_and_goes_once() {
    let rig = Rig::new();
    let router = rig.router();
    router.start();
    let sent = router.send(message("d1", "s1", "hi")).await.unwrap();
    let SendOutcome::Queued { message_id } = sent else {
        panic!("{sent:?}");
    };
    tokio::time::sleep(Duration::from_secs(3600)).await;
    assert_eq!(rig.wire.seen().len(), 0);

    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    router.wake_live("d1");
    settle().await;
    let seen = rig.wire.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].id.as_str(), seen[0].body.as_str()),
        (&*message_id, "hi")
    );
    let row = rig.row(&message_id);
    assert_eq!(row.state, OutboxState::Delivered);
    assert_eq!((row.attempts, row.unanswered), (1, 0));
    assert_eq!(row.recipient.room_id.as_deref(), Some("s1"));
    assert_eq!(seen[0].sent_ms, row.message.created_ms);
    assert_eq!(
        row.message.expires_ms - row.message.created_ms,
        7 * 24 * 60 * 60 * 1000
    );
}

#[tokio::test(start_paused = true)]
async fn a_lost_reply_is_resent_under_the_same_id() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, n| match n {
        0 => Act::Reply(Attempt::NoAnswer("outcome_unknown")),
        _ => Act::Deliver,
    });
    let router = rig.router();
    let sent = router.send(message("d1", "s1", "hi")).await.unwrap();
    let SendOutcome::Queued { message_id } = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(rig.row(&message_id).unanswered, 1);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let seen = rig.wire.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|s| s.id == message_id));
    assert_eq!(seen[0].sent_ms, seen[1].sent_ms);
    assert_eq!(seen[1].at - seen[0].at, Duration::from_secs(1));
    let row = rig.row(&message_id);
    assert_eq!(row.state, OutboxState::Delivered);
    assert_eq!((row.attempts, row.unanswered), (2, 1));
}

#[tokio::test(start_paused = true)]
async fn one_lane_keeps_its_order_through_transient_failures() {
    let rig = Rig::new();
    rig.wire.script(|_, n| match n % 3 {
        0 => Act::Reply(Attempt::NotNow("inbox_full".into())),
        1 => Act::After(Duration::from_millis(50), Box::new(Act::Deliver)),
        _ => Act::Deliver,
    });
    let router = rig.router();
    let mut ids = Vec::new();
    for n in 0..20 {
        ids.push(rig.queue(&router, "d1", "s1", &n.to_string()).await);
    }
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(rig.wire.delivered_ids(), ids);
    assert_eq!(rig.wire.max_per_lane(), 1);
    assert!(
        ids.iter()
            .all(|id| rig.row(id).state == OutboxState::Delivered)
    );
    assert!(rig.wire.seen().len() > 20);
}

#[tokio::test(start_paused = true)]
async fn a_stuck_lane_holds_back_no_other() {
    let rig = Rig::new();
    rig.wire.script(|s, _| {
        if s.to == "s1" {
            Act::Reply(Attempt::NotNow("inbox_full".into()))
        } else {
            Act::Deliver
        }
    });
    let router = rig.router();
    let stuck = rig.queue(&router, "d1", "s1", "a").await;
    let free = [
        rig.queue(&router, "d1", "s2", "b").await,
        rig.queue(&router, "d1", "s2", "c").await,
    ];
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    assert_eq!(rig.wire.delivered_ids(), free);
    assert_eq!(rig.row(&stuck).state, OutboxState::Queued);
    assert_eq!(rig.row(&stuck).last_error.as_deref(), Some("inbox_full"));
    // 1, 2, 5, 10, 30, 30 s.
    tokio::time::sleep(Duration::from_secs(80)).await;
    let tries: Vec<_> = rig
        .wire
        .seen()
        .into_iter()
        .filter(|s| s.to == "s1")
        .collect();
    let gaps: Vec<u64> = tries
        .windows(2)
        .map(|w| (w[1].at - w[0].at).as_secs())
        .collect();
    assert_eq!(gaps, [1, 2, 5, 10, 30, 30]);
}

#[tokio::test(start_paused = true)]
async fn eight_lanes_of_a_daemon_attempt_at_once() {
    let rig = Rig::new();
    rig.wire.script(|_, _| Act::Hold);
    let router = rig.router();
    for n in 0..11 {
        rig.queue(&router, "d1", &format!("s{n}"), "x").await;
    }
    rig.queue(&router, "d2", "s0", "y").await;
    rig.wire.set_live("d1", true);
    rig.wire.set_live("d2", true);
    router.wake_live("d1");
    router.wake_live("d2");
    settle().await;
    let to = |d: &str| rig.wire.seen().iter().filter(|s| s.daemon == d).count();
    assert_eq!((to("d1"), to("d2")), (8, 1));
    // A new lane past the limit gets no inline attempt.
    let extra = rig.queue(&router, "d1", "s99", "z").await;
    assert_eq!(rig.row(&extra).attempts, 0);
    rig.wire.release(100);
    settle().await;
    assert_eq!(rig.wire.delivered_ids().len(), 13);
    assert_eq!(rig.wire.max_per_daemon(), 8);
}

#[tokio::test(start_paused = true)]
async fn a_final_refusal_fails_the_message_and_the_next_goes_out() {
    let rig = Rig::new();
    rig.wire.script(|s, _| {
        if s.body == "a" {
            Act::Reply(Attempt::Refused("archived"))
        } else {
            Act::Deliver
        }
    });
    let router = rig.router();
    let first = rig.queue(&router, "d1", "s1", "a").await;
    let second = rig.queue(&router, "d1", "s1", "b").await;
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    settle().await;
    let seen = rig.wire.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].at, seen[0].at);
    assert_eq!(rig.row(&first).state, OutboxState::Failed);
    assert_eq!(rig.row(&first).last_error.as_deref(), Some("archived"));
    assert_eq!(rig.row(&second).state, OutboxState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn the_inline_attempt_answers_what_was_recorded() {
    let rig = Rig::live("d1");
    rig.wire.script(|s, n| match s.to.as_str() {
        "s2" => Act::Reply(Attempt::Refused("not_found")),
        "s3" if n == 2 => Act::Hang,
        _ => Act::Deliver,
    });
    let router = rig.router();

    let sent = router.send(message("d1", "s1", "a")).await.unwrap();
    let SendOutcome::Delivered {
        message_id,
        delivered: to,
    } = sent
    else {
        panic!("{sent:?}");
    };
    assert_eq!(to, delivered("s1"));
    assert_eq!(rig.row(&message_id).state, OutboxState::Delivered);

    let sent = router.send(message("d1", "s2", "b")).await.unwrap();
    let SendOutcome::Refused { message_id, code } = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(code, "not_found");
    assert_eq!(rig.row(&message_id).state, OutboxState::Failed);

    let before = tokio::time::Instant::now();
    let sent = router.send(message("d1", "s3", "c")).await.unwrap();
    let SendOutcome::Queued { message_id: slow } = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(before.elapsed().as_secs(), 3);
    assert_eq!(rig.row(&slow).unanswered, 1);

    // Behind a queued message: no inline attempt.
    let behind = rig.queue(&router, "d1", "s3", "d").await;
    assert_eq!(rig.row(&behind).attempts, 0);
    assert_eq!(rig.wire.seen().len(), 3);

    tokio::time::sleep(Duration::from_secs(2)).await;
    let bodies: Vec<_> = rig
        .wire
        .seen()
        .into_iter()
        .skip(3)
        .map(|s| s.body)
        .collect();
    assert_eq!(bodies, ["c", "d"]);
    assert_eq!(rig.row(&slow).state, OutboxState::Delivered);
    assert_eq!(rig.row(&behind).state, OutboxState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn concurrent_sends_to_a_lane_keep_outbox_order() {
    let rig = Rig::live("d1");
    rig.wire
        .script(|_, _| Act::After(Duration::from_millis(5), Box::new(Act::Deliver)));
    let router = rig.router();
    let sends = (0..10).map(|n| router.send(message("d1", "s1", &n.to_string())));
    let outcomes = futures_util::future::join_all(sends).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut ids: Vec<_> = outcomes
        .into_iter()
        .map(|o| match o.unwrap() {
            SendOutcome::Delivered { message_id, .. } | SendOutcome::Queued { message_id } => {
                rig.row(&message_id)
            }
            refused @ SendOutcome::Refused { .. } => panic!("{refused:?}"),
        })
        .collect();
    ids.sort_by_key(|row| row.seq);
    let ids: Vec<_> = ids.into_iter().map(|row| row.message.id).collect();
    assert_eq!(rig.wire.delivered_ids(), ids);
    assert_eq!(rig.wire.max_per_lane(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_caller_does_not_cancel_the_attempt() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, n| match n {
        0 => Act::After(Duration::from_secs(1), Box::new(Act::Deliver)),
        _ => Act::Deliver,
    });
    let router = rig.router();
    let dropped = tokio::time::timeout(
        Duration::from_millis(100),
        router.send(message("d1", "s1", "a")),
    )
    .await;
    assert!(dropped.is_err());
    let next = rig.queue(&router, "d1", "s1", "b").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let seen = rig.wire.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(rig.row(&seen[0].id).state, OutboxState::Delivered);
    assert_eq!(seen[1].id, next);
    assert_eq!(rig.row(&next).state, OutboxState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn a_new_router_delivers_what_the_last_one_left() {
    let rig = Rig::live("d1");
    rig.wire.script(|_, n| match n {
        0 => Act::Hang,
        _ => Act::Deliver,
    });
    let router = rig.router();
    let cut = tokio::join!(router.send(message("d1", "s1", "a")), async {
        settle().await;
        router.stop();
    })
    .0
    .unwrap();
    let SendOutcome::Queued { message_id: cut } = cut else {
        panic!("{cut:?}");
    };
    drop(router);
    assert_eq!(rig.row(&cut).state, OutboxState::Queued);
    assert_eq!(rig.row(&cut).unanswered, 1);

    rig.wire.set_live("d1", false);
    let router = rig.router();
    let later = rig.queue(&router, "d1", "s1", "b").await;
    drop(router);
    rig.wire.set_live("d1", true);
    let router = rig.router();
    settle().await;
    assert_eq!(rig.wire.seen().len(), 1);
    router.start();
    settle().await;
    assert_eq!(rig.wire.delivered_ids(), [cut.clone(), later]);
    assert_eq!(rig.row(&cut).state, OutboxState::Delivered);
    assert_eq!(rig.row(&cut).unanswered, 1);
}

#[tokio::test(start_paused = true)]
async fn after_stop_nothing_is_tried() {
    let rig = Rig::new();
    let router = rig.router();
    let queued = rig.queue(&router, "d1", "s1", "a").await;
    router.stop();
    rig.wire.set_live("d1", true);
    router.wake_live("d1");
    router.start();
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(
        router.send(message("d1", "s1", "b")).await,
        Err(SendError::Stopped)
    );
    assert_eq!(rig.wire.seen().len(), 0);
    assert_eq!(rig.row(&queued).state, OutboxState::Queued);
    assert_eq!(rig.row(&queued).attempts, 0);
}

#[test]
fn a_signal_needs_no_runtime_of_the_caller() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let rig = Rig::new();
    let router = MailRouter::new(
        rig.db.clone(),
        rig.wire.clone(),
        rig.inbox.clone(),
        runtime.handle().clone(),
        Timings::default(),
    );
    router.wake_live("d1");
    router.start();
    router.stop();
}
