//! The send caps, checked with the insert.

use std::sync::Arc;
use std::time::Duration;

use super::super::{SendError, Timings};
use super::support::{Rig, message, roomy, settle};
use crate::db::{OutboxCaps, SendRate};
use crate::peer_mail::NewSend;

fn capped(rig: &Rig, caps: OutboxCaps) -> super::super::MailRouter {
    rig.router_with(Timings {
        caps,
        ..Timings::default()
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_hundred_sends_at_once_store_exactly_the_rate() {
    let rig = Rig::new();
    let router = Arc::new(capped(
        &rig,
        OutboxCaps {
            rate: Timings::default().caps.rate,
            ..roomy()
        },
    ));
    let sends = (0..200).map(|n| {
        let router = Arc::clone(&router);
        tokio::spawn(async move { router.send(message("d1", &format!("s{n}"), "x")).await })
    });
    let results = futures_util::future::join_all(sends).await;
    let (stored, refused): (Vec<_>, Vec<_>) = results
        .into_iter()
        .map(Result::unwrap)
        .partition(Result::is_ok);
    assert_eq!(stored.len(), 30);
    assert!(
        refused
            .iter()
            .all(|r| *r == Err(SendError::RateLimited(30)))
    );
    assert_eq!(rig.db.outbox_messages_sent_since("s0", 0).unwrap(), 30);
}

#[tokio::test(start_paused = true)]
async fn each_queue_cap_refuses() {
    let rig = Rig::new();
    let router = capped(
        &rig,
        OutboxCaps {
            rate: SendRate {
                limit: 100,
                window_ms: 60_000,
            },
            queued_per_daemon: 2,
            queued_per_room: 3,
        },
    );
    rig.queue(&router, "d1", "s1", "a").await;
    rig.queue(&router, "d1", "s2", "b").await;
    assert_eq!(
        router.send(message("d1", "s3", "c")).await,
        Err(SendError::DaemonQueueFull(2))
    );
    rig.queue(&router, "d2", "s1", "d").await;
    assert_eq!(
        router.send(message("d2", "s1", "e")).await,
        Err(SendError::RoomQueueFull(3))
    );
    let other = NewSend {
        from_room_id: "s9".to_owned(),
        ..message("d2", "s1", "f")
    };
    assert!(router.send(other).await.is_ok());
    tokio::time::sleep(Duration::from_secs(1)).await;
    settle().await;
    assert_eq!(rig.db.outbox_messages_sent_since("s0", 0).unwrap(), 3);
}
