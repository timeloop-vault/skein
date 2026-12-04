//! `RequestNow` (#796): handed to the handler in arrival order, completed
//! inline, and carrying a stream when the request opens one.

use std::time::Duration;

use serde_json::json;
use skein_proto::streams::PtyEvent;
use skein_proto::wire::decode_pty_event;
use skein_proto::{Reply, Request};

use super::support::{connect, serve, within};
use super::support_streams::{StreamLink, ensure_running, fs_read, plain};

fn path_of(request: &Request) -> String {
    match request {
        Request::Fs(skein_proto::request::FsRequest::ReadFileText { path }) => path.clone(),
        other => panic!("not a read: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hundred_ordered_requests_are_handled_in_order_and_each_answered_with_its_own_value() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let pending: Vec<_> = (0..200)
        .map(|n| client.request_ordered(fs_read(&n.to_string())))
        .collect();
    for (n, answer) in pending.into_iter().enumerate() {
        assert_eq!(
            within("answer", answer).await,
            Ok(Reply::Json(json!(n.to_string()))),
            "request {n}"
        );
    }
    let calls = link.calls.lock();
    assert_eq!(calls.len(), 200);
    assert!(calls.iter().all(|c| c.now && !c.had_stream));
    let order: Vec<String> = calls.iter().map(|c| path_of(&c.request)).collect();
    let want: Vec<String> = (0..200).map(|n| n.to_string()).collect();
    assert_eq!(order, want);
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_requests_reach_the_handler_in_arrival_order_through_request() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let pending: Vec<_> = (0..50)
        .map(|n| client.request(fs_read(&n.to_string())))
        .collect();
    for answer in pending {
        assert!(within("answer", answer).await.is_ok());
    }
    let calls = link.calls.lock();
    assert!(calls.iter().all(|c| !c.now && !c.had_stream));
    let order: Vec<String> = calls.iter().map(|c| path_of(&c.request)).collect();
    let want: Vec<String> = (0..50).map(|n| n.to_string()).collect();
    assert_eq!(order, want);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ordered_stream_opening_request_passes_its_stream_to_request_now() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let (answer, mut rx) = client.request_stream(ensure_running(), true).unwrap();
    assert!(within("answer", answer).await.is_ok());
    {
        let calls = link.calls.lock();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].now && calls[0].had_stream);
    }
    let sink = link.pty().await;
    sink.send(PtyEvent::Data {
        chunk: "now".into(),
    })
    .unwrap();
    let item = within("item", rx.recv()).await.unwrap();
    assert_eq!(
        decode_pty_event(item).unwrap(),
        PtyEvent::Data {
            chunk: "now".into()
        }
    );

    // The same, from a thread that blocks for the answer.
    let c = std::sync::Arc::new(client);
    let blocking = std::sync::Arc::clone(&c);
    let (response, receiver) = within(
        "blocking",
        tokio::task::spawn_blocking(move || {
            blocking.request_stream_now_blocking(ensure_running(), Duration::from_secs(15))
        }),
    )
    .await
    .unwrap();
    assert!(response.is_ok(), "{response:?}");
    assert!(receiver.is_some());
    let calls = link.calls.lock();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].now && calls[1].had_stream);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_stream_opening_request_goes_to_request_with_its_stream() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let (answer, _rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    let calls = link.calls.lock();
    assert!(!calls[0].now && calls[0].had_stream);
}

#[tokio::test(flavor = "multi_thread")]
async fn ordered_and_plain_requests_mix_without_losing_an_answer() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let a = client.request_ordered(plain());
    let b = client.request(plain());
    let c = client.request_ordered(plain());
    for answer in [a, c] {
        assert_eq!(
            within("ordered", answer).await,
            Ok(Reply::Json(json!(null)))
        );
    }
    assert_eq!(within("plain", b).await, Ok(Reply::Json(json!(null))));
    let calls = link.calls.lock();
    assert_eq!(
        calls.iter().map(|c| c.now).collect::<Vec<_>>(),
        [true, false, true]
    );
}
