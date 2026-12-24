use std::time::Duration;

use serde_json::json;
use skein_proto::Reply;
use skein_proto::wire::{CaptureRect, ClientCall, FrameKind, decode_client_reply};

use super::{Fake, plain_request, setup};
use crate::frame_io::{FrameError, read_frame};

fn agent_call() -> ClientCall {
    ClientCall::Agent {
        id: "a1".into(),
        kind: "files.dirty".into(),
        args: json!({"x": 1}),
    }
}

async fn send_call(fake: &mut Fake, channel: u32, call: &ClientCall) {
    let payload = serde_json::to_vec(call).expect("json");
    fake.send(FrameKind::ClientCall, channel, &payload).await;
}

#[tokio::test]
async fn a_call_is_received_and_answered_with_json() {
    let (client, mut fake) = setup();
    let mut calls = client.take_calls().expect("receiver");
    assert!(client.take_calls().is_none());
    send_call(&mut fake, 9, &agent_call()).await;
    let incoming = calls.recv().await.expect("call");
    assert_eq!(incoming.call, agent_call());
    incoming.reply(Ok(Reply::Json(json!({"dirty": []}))));
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::ClientReplyJson);
    assert_eq!(frame.header.channel, 9);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert_eq!(got, Ok(Reply::Json(json!({"dirty": []}))));
}

#[tokio::test]
async fn a_call_is_answered_with_bytes() {
    let (client, mut fake) = setup();
    let mut calls = client.take_calls().expect("receiver");
    let call = ClientCall::Capture {
        rect: CaptureRect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 5.0,
        },
        scale: 2.0,
    };
    send_call(&mut fake, 3, &call).await;
    let incoming = calls.recv().await.expect("call");
    assert_eq!(incoming.call, call);
    incoming.reply(Ok(Reply::Bytes(vec![1, 2, 3])));
    let frame = fake.read().await;
    assert_eq!(frame.header.kind, FrameKind::ClientReplyBytes);
    assert_eq!(frame.header.channel, 3);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert_eq!(got, Ok(Reply::Bytes(vec![1, 2, 3])));
}

#[tokio::test]
async fn a_dropped_call_replies_with_an_error() {
    let (client, mut fake) = setup();
    let mut calls = client.take_calls().expect("receiver");
    send_call(&mut fake, 4, &agent_call()).await;
    drop(calls.recv().await.expect("call"));
    let frame = fake.read().await;
    assert_eq!(frame.header.channel, 4);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert_eq!(got, Err("the client dropped the call".to_string()));
}

#[tokio::test]
async fn without_a_receiver_calls_are_refused() {
    let (client, mut fake) = setup();
    send_call(&mut fake, 5, &agent_call()).await;
    let frame = fake.read().await;
    assert_eq!(frame.header.channel, 5);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert_eq!(got, Err("this client does not answer calls".to_string()));

    // A dropped receiver refuses the same way.
    drop(client.take_calls().expect("receiver"));
    send_call(&mut fake, 6, &agent_call()).await;
    let frame = fake.read().await;
    assert_eq!(frame.header.channel, 6);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert_eq!(got, Err("this client does not answer calls".to_string()));
}

#[tokio::test]
async fn a_malformed_call_replies_and_the_connection_stays_usable() {
    let (client, mut fake) = setup();
    let _calls = client.take_calls().expect("receiver");
    fake.send(FrameKind::ClientCall, 7, b"{\"call\":\"nope\"}")
        .await;
    let frame = fake.read().await;
    assert_eq!(frame.header.channel, 7);
    let got = decode_client_reply(frame.header.kind, &frame.payload).expect("decode");
    assert!(got.expect_err("err").starts_with("malformed client call"));

    let pending = client.request(plain_request());
    let ch = fake.read().await.header.channel;
    fake.respond_ok(ch, json!(true)).await;
    assert_eq!(pending.await, Ok(Reply::Json(json!(true))));
}

#[tokio::test]
async fn an_unanswered_call_does_not_keep_the_connection_open() {
    let (client, mut fake) = setup();
    let mut calls = client.take_calls().expect("receiver");
    send_call(&mut fake, 8, &agent_call()).await;
    let incoming = calls.recv().await.expect("call");
    drop(client);
    let end = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut fake.r))
        .await
        .expect("the connection stayed open");
    assert!(matches!(end, Err(FrameError::Io(_))), "a frame was written");
    // A late answer goes nowhere.
    incoming.reply(Ok(Reply::Json(json!({}))));
}

#[tokio::test]
async fn the_receiver_ends_when_the_connection_closes() {
    let (client, fake) = setup();
    let mut calls = client.take_calls().expect("receiver");
    drop(fake);
    assert!(calls.recv().await.is_none());
    assert!(client.take_calls().is_none());
}
