use serde_json::json;
use skein_proto::streams::PtyEvent;
use skein_proto::wire::{FrameKind, StreamItem, decode_pty_event};

use super::{plain_request, setup, stream_request};

#[tokio::test]
async fn items_before_and_after_the_response_arrive_in_order() {
    let (client, mut fake) = setup();
    let (answer, mut rx) = client
        .request_stream(stream_request(), false)
        .expect("open");
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::Request);
    let ch = frame.header.channel;

    fake.send(FrameKind::StreamBytes, ch, b"one").await;
    fake.respond_ok(ch, json!({"pid": 1})).await;
    fake.send(FrameKind::StreamBytes, ch, b"two").await;
    fake.send(FrameKind::StreamJson, ch, br#"{"kind":"exit","code":0}"#)
        .await;
    fake.send(FrameKind::StreamEnd, ch, &[]).await;

    assert!(answer.await.is_ok());
    let first = rx.recv().await.expect("first");
    assert_eq!(first, StreamItem::Bytes(b"one".to_vec()));
    assert_eq!(
        decode_pty_event(first).expect("decode"),
        PtyEvent::Data {
            chunk: "one".into()
        }
    );
    assert_eq!(rx.recv().await, Some(StreamItem::Bytes(b"two".to_vec())));
    let exit = rx.recv().await.expect("exit");
    assert_eq!(
        decode_pty_event(exit).expect("decode"),
        PtyEvent::Exit { code: Some(0) }
    );
    assert_eq!(rx.recv().await, None);
}

#[tokio::test]
async fn the_id_is_held_until_stream_end() {
    let (client, mut fake) = setup();
    let (answer, mut rx) = client.request_stream(stream_request(), true).expect("open");
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::RequestNow);
    let ch = frame.header.channel;
    fake.respond_ok(ch, json!({})).await;
    assert!(answer.await.is_ok());

    for _ in 0..3 {
        let answer = client.request(plain_request());
        let f = fake.read().await;
        assert_ne!(f.header.channel, ch);
        fake.respond_ok(f.header.channel, json!(true)).await;
        assert!(answer.await.is_ok());
    }
    assert_eq!(client.inner.shared.lock().streams.len(), 1);

    fake.send(FrameKind::StreamEnd, ch, &[]).await;
    assert_eq!(rx.recv().await, None);
    assert!(client.inner.shared.lock().streams.is_empty());
}

#[tokio::test]
async fn an_error_response_waits_for_stream_end() {
    let (client, mut fake) = setup();
    let (answer, mut rx) = client
        .request_stream(stream_request(), false)
        .expect("open");
    let ch = fake.read().await.header.channel;
    fake.respond_err(ch, "nope").await;
    assert_eq!(answer.await, Err("nope".to_string()));
    assert_eq!(client.inner.shared.lock().streams.len(), 1);
    fake.send(FrameKind::StreamEnd, ch, &[]).await;
    assert_eq!(rx.recv().await, None);
}

#[tokio::test]
async fn dropping_the_receiver_sends_stream_close() {
    let (client, mut fake) = setup();
    let (answer, rx) = client
        .request_stream(stream_request(), false)
        .expect("open");
    let ch = fake.read().await.header.channel;
    fake.respond_ok(ch, json!({})).await;
    assert!(answer.await.is_ok());

    drop(rx);
    let close = fake.read().await;
    assert_eq!(close.header.kind, FrameKind::StreamClose);
    assert_eq!(close.header.channel, ch);
    assert_eq!(close.payload.len(), 0);

    // Items in flight are dropped quietly, the end frees the id, and the
    // connection stays usable.
    fake.send(FrameKind::StreamBytes, ch, b"late").await;
    fake.send(FrameKind::StreamEnd, ch, &[]).await;
    let answer = client.request(plain_request());
    let f = fake.read().await;
    assert_eq!(f.header.kind, FrameKind::Request);
    fake.respond_ok(f.header.channel, json!(true)).await;
    assert!(answer.await.is_ok());
    assert!(client.inner.shared.lock().streams.is_empty());
}

#[tokio::test]
async fn a_request_without_a_stream_kind_is_refused_and_writes_nothing() {
    let (client, mut fake) = setup();
    assert!(client.request_stream(plain_request(), false).is_err());
    // Nothing was written: the next frame is the one we send now.
    let answer = client.request(plain_request());
    let f = fake.read().await;
    assert_eq!(f.header.kind, FrameKind::Request);
    fake.respond_ok(f.header.channel, json!(true)).await;
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn connection_drop_ends_open_streams() {
    let (client, mut fake) = setup();
    let (_answer, mut rx) = client
        .request_stream(stream_request(), false)
        .expect("open");
    let _ = fake.read().await;
    drop(fake);
    assert_eq!(rx.recv().await, None);
}

#[tokio::test]
async fn frames_on_an_unknown_channel_do_not_close_the_connection() {
    let (client, mut fake) = setup();
    fake.send(FrameKind::StreamJson, 999, b"null").await;
    fake.send(FrameKind::StreamBytes, 999, b"x").await;
    fake.send(FrameKind::Event, 999, b"{}").await;
    fake.send(FrameKind::StreamEnd, 999, &[]).await;
    let answer = client.request(plain_request());
    let f = fake.read().await;
    fake.respond_ok(f.header.channel, json!(true)).await;
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn a_client_only_frame_kind_from_the_daemon_closes() {
    let (client, mut fake) = setup();
    fake.send(FrameKind::Subscribe, 1, b"{}").await;
    client.closed().await;
}
