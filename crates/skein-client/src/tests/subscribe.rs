use serde_json::json;
use skein_proto::wire::{FrameKind, Subscribe};
use skein_proto::{LoggedEvent, Replay};

use super::{plain_request, setup};

fn event(seq: u64) -> LoggedEvent {
    LoggedEvent {
        seq,
        event: "skein://x".into(),
        payload: format!("{{\"seq\":{seq}}}"),
    }
}

fn event_json(seq: u64) -> Vec<u8> {
    serde_json::to_vec(&event(seq)).expect("json")
}

#[tokio::test]
async fn replay_events_then_live_events_in_order() {
    let (client, mut fake) = setup();
    let call = client.subscribe("inst-1", 4);
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::Subscribe);
    let sub: Subscribe = serde_json::from_slice(&frame.payload).expect("subscribe");
    assert_eq!(
        sub,
        Subscribe {
            instance_id: "inst-1".into(),
            since: 4
        }
    );
    let ch = frame.header.channel;
    let replay = Replay::Events {
        events: vec![event(5)],
        seq: 5,
    };
    fake.respond_ok(ch, serde_json::to_value(&replay).expect("value"))
        .await;
    fake.send(FrameKind::Event, ch, &event_json(6)).await;
    fake.send(FrameKind::Event, ch, &event_json(7)).await;

    let (got, mut rx) = call.await.expect("subscribed");
    assert_eq!(got, replay);
    assert_eq!(rx.recv().await, Some(event(6)));
    assert_eq!(rx.recv().await, Some(event(7)));
    fake.send(FrameKind::StreamEnd, ch, &[]).await;
    assert_eq!(rx.recv().await, None);
}

#[tokio::test]
async fn a_gap_decodes() {
    let (client, mut fake) = setup();
    let call = client.subscribe("other", 99);
    let ch = fake.read().await.header.channel;
    let gap = Replay::Gap { seq: 12 };
    fake.respond_ok(ch, serde_json::to_value(&gap).expect("value"))
        .await;
    let (got, _rx) = call.await.expect("subscribed");
    assert_eq!(got, gap);
}

#[tokio::test]
async fn an_error_answer_is_an_error_and_sends_no_close() {
    let (client, mut fake) = setup();
    let call = client.subscribe("inst-1", 0);
    let ch = fake.read().await.header.channel;
    fake.respond_err(ch, "already subscribed").await;
    assert_eq!(call.await.err(), Some("already subscribed".to_string()));
    // Whatever the daemon sends for it next is absorbed; no StreamClose was
    // written, so the next frame on the wire is the next request.
    fake.send(FrameKind::StreamEnd, ch, &[]).await;
    let answer = client.request(plain_request());
    let f = fake.read().await;
    assert_eq!(f.header.kind, FrameKind::Request);
    fake.respond_ok(f.header.channel, json!(true)).await;
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn dropping_the_receiver_sends_stream_close() {
    let (client, mut fake) = setup();
    let call = client.subscribe("inst-1", 0);
    let ch = fake.read().await.header.channel;
    fake.respond_ok(ch, json!({"type":"gap","seq":0})).await;
    let (_replay, rx) = call.await.expect("subscribed");
    drop(rx);
    let close = fake.read().await;
    assert_eq!(close.header.kind, FrameKind::StreamClose);
    assert_eq!(close.header.channel, ch);
    fake.send(FrameKind::Event, ch, &event_json(1)).await;
    fake.send(FrameKind::StreamEnd, ch, &[]).await;
}

#[tokio::test]
async fn connection_drop_ends_the_subscription() {
    let (client, mut fake) = setup();
    let call = client.subscribe("inst-1", 0);
    let ch = fake.read().await.header.channel;
    fake.respond_ok(ch, json!({"type":"gap","seq":0})).await;
    let (_replay, mut rx) = call.await.expect("subscribed");
    drop(fake);
    assert_eq!(rx.recv().await, None);
}

#[tokio::test]
async fn connection_drop_fails_a_pending_subscribe() {
    let (client, mut fake) = setup();
    let call = client.subscribe("inst-1", 0);
    let _ = fake.read().await;
    drop(fake);
    assert_eq!(
        call.await.err(),
        Some("daemon connection closed".to_string())
    );
}
