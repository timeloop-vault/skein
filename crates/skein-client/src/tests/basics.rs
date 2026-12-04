use std::time::Duration;

use serde_json::json;
use skein_proto::wire::FrameKind;

use super::{plain_request, setup, stream_request};

#[tokio::test]
async fn request_ordered_writes_a_request_now_frame() {
    let (client, mut fake) = setup();
    let answer = client.request_ordered(plain_request());
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::RequestNow);
    fake.respond_ok(frame.header.channel, json!(true)).await;
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn plain_request_still_writes_a_request_frame() {
    let (client, mut fake) = setup();
    let answer = client.request(plain_request());
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::Request);
    fake.respond_ok(frame.header.channel, json!(1)).await;
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn request_now_blocking_returns_the_answer() {
    let (client, mut fake) = setup();
    let c = client.clone();
    let call = tokio::task::spawn_blocking(move || {
        c.request_now_blocking(plain_request(), Duration::from_secs(5))
    });
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::RequestNow);
    fake.respond_ok(frame.header.channel, json!("yes")).await;
    assert!(call.await.expect("join").is_ok());
}

#[tokio::test]
async fn request_now_blocking_times_out() {
    let (client, mut fake) = setup();
    let c = client.clone();
    let call = tokio::task::spawn_blocking(move || {
        c.request_now_blocking(plain_request(), Duration::from_millis(50))
    });
    let _ = fake.read().await; // read, never answered
    let r = call.await.expect("join");
    assert_eq!(r, Err("daemon did not answer in time".to_string()));
}

#[tokio::test]
async fn request_stream_now_blocking_returns_response_and_receiver() {
    let (client, mut fake) = setup();
    let c = client.clone();
    let call = tokio::task::spawn_blocking(move || {
        c.request_stream_now_blocking(stream_request(), Duration::from_secs(5))
    });
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::RequestNow);
    fake.respond_ok(frame.header.channel, json!({})).await;
    let (response, receiver) = call.await.expect("join");
    assert!(response.is_ok());
    assert!(receiver.is_some());
}

#[tokio::test]
async fn connection_drop_fails_pending_requests() {
    let (client, mut fake) = setup();
    let answer = client.request(plain_request());
    let _ = fake.read().await;
    drop(fake);
    assert_eq!(answer.await, Err("daemon connection closed".to_string()));
    client.closed().await;
}
