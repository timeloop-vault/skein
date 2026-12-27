//! Many senders against a link that flaps, on real threads and a real clock.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use super::super::Timings;
use super::support::{Act, Rig, message, roomy};
use crate::db::OutboxState;
use crate::peer_mail::{Attempt, SendOutcome};

const SENDS: usize = 200;
const LANES: usize = 12;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_lost_or_reordered_while_the_link_flaps() {
    let rig = Rig::new();
    rig.wire.script(|_, n| match n % 7 {
        1 => Act::Reply(Attempt::NotNow("rate_limited".into())),
        3 => Act::Reply(Attempt::NoAnswer("outcome_unknown")),
        5 => Act::After(Duration::from_millis(2), Box::new(Act::Deliver)),
        _ => Act::Deliver,
    });
    let router = Arc::new(rig.router_with(Timings {
        backoff: vec![Duration::from_millis(2), Duration::from_millis(5)],
        inline_timeout: Duration::from_millis(500),
        attempt_timeout: Duration::from_millis(500),
        caps: roomy(),
        ..Timings::default()
    }));
    router.start();

    let flapping = {
        let (wire, router) = (rig.wire.clone(), Arc::clone(&router));
        tokio::spawn(async move {
            for n in 0..150 {
                wire.set_live("d1", n % 2 == 0);
                if n % 2 == 0 {
                    router.wake_live("d1");
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            wire.set_live("d1", true);
            router.wake_live("d1");
        })
    };
    let sends: Vec<_> = (0..SENDS)
        .map(|n| {
            let router = Arc::clone(&router);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(n as u64 % 100)).await;
                let to = format!("s{}", n % LANES);
                match router.send(message("d1", &to, "x")).await.unwrap() {
                    SendOutcome::Delivered { message_id, .. }
                    | SendOutcome::Queued { message_id } => message_id,
                    refused @ SendOutcome::Refused { .. } => panic!("{refused:?}"),
                }
            })
        })
        .collect();
    let mut ids = Vec::new();
    for send in sends {
        ids.push(send.await.unwrap());
    }
    flapping.await.unwrap();

    let all_delivered = async {
        while ids
            .iter()
            .any(|id| rig.row(id).state != OutboxState::Delivered)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), all_delivered)
        .await
        .expect("mail left in the outbox");

    let delivered: HashSet<String> = rig.wire.delivered_ids().into_iter().collect();
    assert!(ids.iter().all(|id| delivered.contains(id)));
    assert_eq!(rig.wire.max_per_lane(), 1);

    // Per lane the wire sees seq never go back: first appearances are in
    // order, and nothing older follows a newer message.
    let mut newest: HashMap<String, i64> = HashMap::new();
    for seen in rig.wire.seen() {
        let seq = rig.row(&seen.id).seq;
        let last = newest.entry(seen.to).or_insert(seq);
        assert!(seq >= *last, "seq {seq} after {last}");
        *last = seq;
    }
}
