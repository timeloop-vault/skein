//! The event subscription through the real client (#796): replay, live,
//! gaps and reconnecting.

use skein_proto::{LoggedEvent, Replay};

use super::support::{connect, events_with_caps, serve_on, serve_with, test_endpoint, within};
use super::support_streams::{StreamLink, emit};

fn seqs(events: &[LoggedEvent]) -> Vec<u64> {
    events.iter().map(|e| e.seq).collect()
}

async fn live(rx: &mut skein_client::EventReceiver) -> LoggedEvent {
    within("a live event", rx.recv()).await.expect("an event")
}

fn events_of(replay: Replay) -> (Vec<LoggedEvent>, u64) {
    match replay {
        Replay::Events { events, seq } => (events, seq),
        Replay::Gap { seq } => panic!("unexpected gap at {seq}"),
    }
}

#[tokio::test]
async fn events_before_subscribing_are_the_replay_and_later_ones_live_each_once_in_order() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    for n in 1..=3 {
        emit(&s.events, n);
    }
    let client = connect(s.endpoint()).await;
    let (replay, mut rx) = within("subscribe", client.subscribe(client.instance_id(), 0))
        .await
        .unwrap();
    let (replayed, seq) = events_of(replay);
    assert_eq!((seqs(&replayed), seq), (vec![1, 2, 3], 3));

    for n in 4..=8 {
        emit(&s.events, n);
    }
    let mut got = Vec::new();
    for _ in 4..=8 {
        got.push(live(&mut rx).await);
    }
    assert_eq!(seqs(&got), [4, 5, 6, 7, 8]);
    assert!(got.iter().all(|e| e.event == "tick"));
    let first: serde_json::Value = serde_json::from_str(&got[0].payload).unwrap();
    assert_eq!(first["seq"], 4);
    assert_eq!(first["n"], 4);
    // Each once: nothing else is queued.
    emit(&s.events, 9);
    assert_eq!(live(&mut rx).await.seq, 9);
}

#[tokio::test]
async fn a_wrong_instance_id_gets_a_gap_and_then_live_events() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    emit(&s.events, 1);
    emit(&s.events, 2);
    let client = connect(s.endpoint()).await;
    let (replay, mut rx) = within("subscribe", client.subscribe("not-this-daemon", 0))
        .await
        .unwrap();
    assert_eq!(replay, Replay::Gap { seq: 2 });
    emit(&s.events, 3);
    assert_eq!(live(&mut rx).await.seq, 3);
}

#[tokio::test]
async fn a_since_older_than_the_log_or_ahead_of_the_daemon_gets_a_gap_and_goes_live() {
    let events = events_with_caps(4);
    let s = serve_with(test_endpoint(), StreamLink::new(), events, None);
    for n in 1..=10 {
        emit(&s.events, n);
    }
    let client = connect(s.endpoint()).await;

    let (replay, mut rx) = within("old", client.subscribe(client.instance_id(), 2))
        .await
        .unwrap();
    assert_eq!(replay, Replay::Gap { seq: 10 });
    emit(&s.events, 11);
    assert_eq!(live(&mut rx).await.seq, 11);
    drop(rx);

    // Within the log, the replay is exactly what is newer.
    let (replay, rx) = within("inside", client.subscribe(client.instance_id(), 8))
        .await
        .unwrap();
    assert_eq!(seqs(&events_of(replay).0), [9, 10, 11]);
    drop(rx);

    let (replay, _rx) = within("ahead", client.subscribe(client.instance_id(), 500))
        .await
        .unwrap();
    assert_eq!(replay, Replay::Gap { seq: 11 });
}

#[tokio::test]
async fn a_reconnecting_client_gets_exactly_the_events_it_missed_then_live_ones() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    let a = connect(s.endpoint()).await;
    let instance = a.instance_id().to_owned();
    let (replay, mut rx) = within("a", a.subscribe(&instance, 0)).await.unwrap();
    assert_eq!(events_of(replay).0.len(), 0);
    for n in 1..=5 {
        emit(&s.events, n);
    }
    let mut last = 0;
    for _ in 1..=5 {
        last = live(&mut rx).await.seq;
    }
    assert_eq!(last, 5);
    drop(rx);
    drop(a);
    for n in 6..=9 {
        emit(&s.events, n);
    }

    let b = connect(s.endpoint()).await;
    let (replay, mut rx) = within("b", b.subscribe(&instance, last)).await.unwrap();
    let (missed, seq) = events_of(replay);
    assert_eq!((seqs(&missed), seq), (vec![6, 7, 8, 9], 9));
    emit(&s.events, 10);
    emit(&s.events, 11);
    assert_eq!(live(&mut rx).await.seq, 10);
    assert_eq!(live(&mut rx).await.seq, 11);
}
