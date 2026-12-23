//! The socket server and client (#795), end to end over a real named pipe or
//! Unix socket. Behaviours here: hello, versions, requests and responses,
//! the real dispatcher, concurrency. Protocol errors, the client's failure
//! behaviour and permissions are in the sibling modules.

mod client_calls;
mod client_failure;
mod client_ids;
mod e2e_disconnect;
mod e2e_events;
mod e2e_frames;
mod e2e_latency;
mod e2e_pty;
mod e2e_reattach;
mod in_flight;
mod lifecycle;
mod ordered;
mod origin;
mod peer_hello;
mod perms;
mod protocol;
mod shutdown;
mod streams;
mod subscribe;
mod subscribe_raw;
pub(super) mod support;
mod support_e2e;
mod support_streams;

use std::time::Duration;

use serde_json::{Value, json};
use skein_client::ConnectError;
use skein_proto::request::{FsRequest, RoomsRequest};
use skein_proto::wire::{ClientKind, FrameKind, Hello, HelloReply, parse_hello_reply};
use skein_proto::{PROTO_VERSION, Reply, Request};
use support::{
    FakeLink, app_hello, connect, expect_closed, raw_connect, read_frame, serve, within,
    write_frame,
};

use super::{DaemonLink, InProcessLink};

fn flush() -> Request {
    Request::Rooms(RoomsRequest::Flush)
}

fn read_file(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

#[tokio::test]
async fn hello_succeeds_and_the_client_sees_build_and_instance_id() {
    let s = serve(FakeLink::answering(Ok(Reply::Json(Value::Null))));
    let client = connect(s.endpoint()).await;
    assert_eq!(client.build(), "build-under-test");
    assert_eq!(client.instance_id(), s.events.instance_id());
}

#[tokio::test]
async fn a_newer_client_is_refused_naming_both_versions_and_the_server_carries_on() {
    let link = FakeLink::answering(Ok(Reply::Json(json!(1))));
    let s = serve(link.clone());
    let mut hello = app_hello();
    hello.proto_version = PROTO_VERSION + 1;

    let err = within(
        "connect",
        skein_client::Client::connect(s.endpoint(), hello),
    )
    .await
    .err()
    .expect("a refusal");
    let ConnectError::VersionMismatch {
        client,
        daemon,
        message,
    } = err
    else {
        panic!("expected VersionMismatch, got {err:?}");
    };
    assert_eq!(client, PROTO_VERSION + 1);
    assert_eq!(daemon, PROTO_VERSION);
    assert!(message.contains(&client.to_string()), "{message}");
    assert!(message.contains(&daemon.to_string()), "{message}");
    assert!(link.seen.lock().is_empty());

    // A well-behaved client is still served.
    let ok = connect(s.endpoint()).await;
    assert_eq!(
        within("request", ok.request(flush())).await,
        Ok(Reply::Json(json!(1)))
    );
}

#[tokio::test]
async fn a_future_hello_with_unknown_fields_gets_a_refused_reply_then_eof() {
    let s = serve(FakeLink::answering(Ok(Reply::Json(Value::Null))));
    let mut raw = raw_connect(s.endpoint()).await;
    let future = json!({
        "protoVersion": PROTO_VERSION + 1,
        "clientKind": "hologram",
        "capabilities": ["design", "telepathy"],
        "somethingNew": {"a": [1, 2, 3]}
    });
    write_frame(
        &mut raw,
        FrameKind::Hello,
        0,
        &serde_json::to_vec(&future).unwrap(),
    )
    .await;

    let (header, payload) = within("reply", read_frame(&mut raw)).await.unwrap();
    assert_eq!(header.kind, FrameKind::HelloReply);
    assert_eq!(header.channel, 0);
    let HelloReply::Refused {
        proto_version,
        client_proto_version,
        message,
        ..
    } = parse_hello_reply(&payload).unwrap()
    else {
        panic!("expected a refusal: {}", String::from_utf8_lossy(&payload));
    };
    assert_eq!(proto_version, PROTO_VERSION);
    assert_eq!(client_proto_version, PROTO_VERSION + 1);
    assert!(message.contains(&proto_version.to_string()), "{message}");
    assert!(
        message.contains(&client_proto_version.to_string()),
        "{message}"
    );
    expect_closed(&mut raw).await;
}

#[tokio::test]
async fn a_json_reply_an_error_and_non_utf8_bytes_round_trip_exactly() {
    let blob: Vec<u8> = (0..=255u8).chain([0xff, 0xfe, 0x00, 0xc3, 0x28]).collect();
    let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let (b1, b2) = (blob.clone(), big.clone());
    let link = FakeLink::new(move |req| {
        let Request::Fs(FsRequest::ReadFileText { path }) = req else {
            return (Duration::ZERO, Err("unexpected".into()));
        };
        let response = match path.as_str() {
            "json" => Ok(Reply::Json(json!({"a": [1, null, "ü"], "n": 1.5}))),
            "err" => Err("no such room \"x\"\n".to_owned()),
            "bytes" => Ok(Reply::Bytes(b1.clone())),
            "big" => Ok(Reply::Bytes(b2.clone())),
            "empty" => Ok(Reply::Bytes(vec![])),
            _ => Err("unknown".to_owned()),
        };
        (Duration::ZERO, response)
    });
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let ask = |p: &str| within("request", client.request(read_file(p)));
    assert_eq!(
        ask("json").await,
        Ok(Reply::Json(json!({"a": [1, null, "ü"], "n": 1.5})))
    );
    assert_eq!(ask("err").await, Err("no such room \"x\"\n".to_owned()));
    assert_eq!(ask("bytes").await, Ok(Reply::Bytes(blob)));
    assert_eq!(ask("big").await, Ok(Reply::Bytes(big)));
    assert_eq!(ask("empty").await, Ok(Reply::Bytes(vec![])));
    assert_eq!(link.seen.lock().len(), 5);
}

#[tokio::test]
async fn the_request_reaches_the_handler_unchanged() {
    let link = FakeLink::answering(Ok(Reply::Json(Value::Null)));
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;
    let sent = read_file("some/where ü.txt");
    within("request", client.request(sent.clone()))
        .await
        .unwrap();
    let seen = link.seen.lock();
    assert_eq!(
        serde_json::to_value(&seen[0]).unwrap(),
        serde_json::to_value(&sent).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_dispatcher_answers_over_the_socket_as_it_does_in_process() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let link = std::sync::Arc::new(InProcessLink::new(dispatcher));
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let load = || Request::Rooms(RoomsRequest::Load);
    let over_socket = within("load", client.request(load())).await;
    let in_process = within("load", link.request(load(), None)).await;
    let Ok(Reply::Json(remote)) = over_socket else {
        panic!("load over the socket: {over_socket:?}");
    };
    assert_eq!(remote["rooms"], json!([]));
    assert_eq!(Ok(Reply::Json(remote)), in_process);

    // A request the dispatcher refuses comes back as the same error.
    let apply = || Request::Rooms(RoomsRequest::Flush);
    assert_eq!(
        within("flush", client.request(apply())).await,
        within("flush", link.request(apply(), None)).await
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_dispatcher_opens_a_stream_over_the_socket_and_the_connection_lives() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let s = serve(std::sync::Arc::new(InProcessLink::new(dispatcher)));
    let client = connect(s.endpoint()).await;

    let watched = tempfile::TempDir::new().unwrap();
    let watch = Request::Git(skein_proto::request::GitRequest::WatchStart {
        path: watched.path().to_string_lossy().into_owned(),
        skip_ignored: None,
    });
    let (answer, mut ticks) = client.request_stream(watch, false).unwrap();
    let opened = within("watch", answer).await;
    assert!(opened.is_ok(), "{opened:?}");

    // A change in the folder arrives as a unit item (the watcher debounces,
    // so keep touching until one comes).
    let mut tick = None;
    for n in 0..100 {
        std::fs::write(watched.path().join("f.txt"), n.to_string()).unwrap();
        if let Ok(item) = tokio::time::timeout(Duration::from_millis(300), ticks.recv()).await {
            tick = item;
            break;
        }
    }
    assert_eq!(
        tick,
        Some(skein_proto::wire::StreamItem::Json(b"null".to_vec()))
    );

    let after = within("load", client.request(Request::Rooms(RoomsRequest::Load))).await;
    assert!(after.is_ok(), "{after:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn many_requests_in_flight_on_one_client_each_get_their_own_answer() {
    // Later requests answer sooner, so responses cross on the wire.
    let link = FakeLink::new(|req| {
        let Request::Fs(FsRequest::ReadFileText { path }) = req else {
            return (Duration::ZERO, Err("unexpected".into()));
        };
        let n: u64 = path.parse().unwrap();
        (
            Duration::from_millis((63 - n % 64) * 3),
            Ok(Reply::Json(json!({ "echo": n }))),
        )
    });
    let s = serve(link);
    let client = connect(s.endpoint()).await;

    let futures: Vec<_> = (0..200u64)
        .map(|n| (n, client.request(read_file(&n.to_string()))))
        .collect();
    let tasks: Vec<_> = futures
        .into_iter()
        .map(|(n, f)| tokio::spawn(async move { (n, f.await) }))
        .collect();
    for t in tasks {
        let (n, answer) = within("answer", t).await.unwrap();
        assert_eq!(answer, Ok(Reply::Json(json!({ "echo": n }))), "request {n}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clients_connected_at_once_both_work() {
    let s = serve(FakeLink::new(|req| {
        let Request::Fs(FsRequest::ReadFileText { path }) = req else {
            return (Duration::ZERO, Err("unexpected".into()));
        };
        (Duration::from_millis(5), Ok(Reply::Json(json!(path))))
    }));
    let a = connect(s.endpoint()).await;
    let b = skein_client::Client::connect(s.endpoint(), Hello::new(ClientKind::Tray, vec![]))
        .await
        .unwrap();
    let (ra, rb) = within(
        "both",
        futures_util::future::join(a.request(read_file("a")), b.request(read_file("b"))),
    )
    .await;
    assert_eq!(ra, Ok(Reply::Json(json!("a"))));
    assert_eq!(rb, Ok(Reply::Json(json!("b"))));
    drop(a);
    assert_eq!(
        within("b after a left", b.request(read_file("b2"))).await,
        Ok(Reply::Json(json!("b2")))
    );
}
