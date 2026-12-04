//! Per-call streams over the socket (#796): items, ends, errors, closes.

use serde_json::json;
use skein_proto::streams::PtyEvent;
use skein_proto::wire::{FrameKind, StreamItem, decode_json_item, decode_pty_event};
use skein_proto::{Reply, Response};

use super::support::{connect, serve, within, write_frame, write_request};
use super::support_streams::{
    StreamLink, claude_attach, claude_event, design_watch, ensure_running, eventually, frame,
    opencode_attach, opencode_event, plain, raw_session, response,
};
use crate::dispatch::ClientStream;
use crate::stream_sink::StreamSink;

#[tokio::test]
async fn pty_events_arrive_in_order_and_decode_to_the_same_events() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;
    let (answer, mut rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());

    let sink = link.pty().await;
    let sent = [
        PtyEvent::Data {
            chunk: "hello\r\n".into(),
        },
        PtyEvent::Grid { rows: 24, cols: 80 },
        PtyEvent::Data { chunk: "x".into() },
        PtyEvent::Exit { code: Some(3) },
    ];
    for e in &sent {
        sink.send(e.clone()).unwrap();
    }
    for want in &sent {
        let item = within("item", rx.recv()).await.expect("an item");
        assert_eq!(
            matches!(item, StreamItem::Bytes(_)),
            matches!(want, PtyEvent::Data { .. })
        );
        assert_eq!(&decode_pty_event(item).unwrap(), want);
    }
    drop(sink);
    assert_eq!(within("end", rx.recv()).await, None);
}

#[tokio::test]
async fn multibyte_data_is_one_stream_bytes_frame_with_exactly_the_chunks_bytes() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    let (h, payload) = frame(&mut raw).await;
    assert!(response(h.kind, &payload).is_ok());
    let sink = link.pty().await;

    for chunk in ["å€😀", "┌──┐\r\n│ä│\r\n└──┘", "\u{1b}[31mred\u{1b}[0m", ""]
    {
        sink.send(PtyEvent::Data {
            chunk: chunk.to_owned(),
        })
        .unwrap();
        let (h, payload) = frame(&mut raw).await;
        assert_eq!(h.kind, FrameKind::StreamBytes);
        assert_eq!(h.channel, 1);
        assert_eq!(payload, chunk.as_bytes(), "{chunk:?}");
    }
    sink.send(PtyEvent::Grid { rows: 3, cols: 4 }).unwrap();
    let (h, payload) = frame(&mut raw).await;
    assert_eq!(h.kind, FrameKind::StreamJson);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&payload).unwrap(),
        json!({"kind": "grid", "rows": 3, "cols": 4})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_mebibyte_chunk_round_trips() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;
    let (answer, mut rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    let sink = link.pty().await;

    let chunk = "å€😀 line\r\n".repeat(80_000);
    assert!(chunk.len() >= 1 << 20);
    sink.send(PtyEvent::Data {
        chunk: chunk.clone(),
    })
    .unwrap();
    let item = within("item", rx.recv()).await.unwrap();
    assert_eq!(decode_pty_event(item).unwrap(), PtyEvent::Data { chunk });
}

#[tokio::test]
async fn unit_claude_and_opencode_sinks_each_deliver_one_json_item() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;

    let (a, mut unit_rx) = client.request_stream(design_watch(), false).unwrap();
    assert!(within("answer", a).await.is_ok());
    let ClientStream::Unit(unit) = link.stream().await else {
        panic!("not a unit stream");
    };
    unit.send(()).unwrap();
    let item = within("unit", unit_rx.recv()).await.unwrap();
    assert_eq!(item, StreamItem::Json(b"null".to_vec()));
    decode_json_item::<()>(item).unwrap();

    let (a, mut claude_rx) = client.request_stream(claude_attach(), false).unwrap();
    assert!(within("answer", a).await.is_ok());
    let ClientStream::Claude(claude) = link.stream().await else {
        panic!("not a claude stream");
    };
    claude.send(claude_event()).unwrap();
    let item = within("claude", claude_rx.recv()).await.unwrap();
    assert!(matches!(item, StreamItem::Json(_)));
    assert_eq!(
        serde_json::to_value(decode_json_item::<skein_proto::streams::ClaudeEvent>(item).unwrap())
            .unwrap(),
        serde_json::to_value(claude_event()).unwrap()
    );

    let (a, mut opencode_rx) = client.request_stream(opencode_attach(), false).unwrap();
    assert!(within("answer", a).await.is_ok());
    let ClientStream::Opencode(opencode) = link.stream().await else {
        panic!("not an opencode stream");
    };
    opencode.send(opencode_event()).unwrap();
    let item = within("opencode", opencode_rx.recv()).await.unwrap();
    assert!(matches!(item, StreamItem::Json(_)));
    assert_eq!(
        serde_json::to_value(
            decode_json_item::<skein_proto::streams::OpencodeEvent>(item).unwrap()
        )
        .unwrap(),
        serde_json::to_value(opencode_event()).unwrap()
    );
}

#[tokio::test]
async fn when_the_daemon_drops_the_sink_the_client_ends_and_the_wire_has_one_last_stream_end() {
    let link = StreamLink::new();
    let s = serve(link.clone());

    // The client's view.
    let client = connect(s.endpoint()).await;
    let (answer, mut rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    drop(link.pty().await);
    assert_eq!(within("end", rx.recv()).await, None);

    // The wire: items, then exactly one StreamEnd, then nothing on the channel.
    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 5, &ensure_running()).await;
    frame(&mut raw).await;
    let sink = link.pty().await;
    sink.send(PtyEvent::Data { chunk: "a".into() }).unwrap();
    sink.send(PtyEvent::Exit { code: None }).unwrap();
    drop(sink);
    write_request(&mut raw, 6, &plain()).await;
    let mut on_five = Vec::new();
    loop {
        let (h, _) = frame(&mut raw).await;
        if h.channel == 6 {
            assert_eq!(h.kind, FrameKind::ResponseJson);
            break;
        }
        assert_eq!(h.channel, 5);
        on_five.push(h.kind);
    }
    assert_eq!(
        on_five,
        [
            FrameKind::StreamBytes,
            FrameKind::StreamJson,
            FrameKind::StreamEnd
        ]
    );
}

#[tokio::test]
async fn when_the_client_drops_the_receiver_sends_fail_and_nothing_more_is_written() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;
    let (answer, rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    let sink = link.pty().await;
    sink.send(PtyEvent::Data { chunk: "a".into() }).unwrap();
    drop(rx);
    eventually("send fails after the receiver is gone", || {
        sink.send(PtyEvent::Data { chunk: "b".into() }).is_err()
    })
    .await;
    drop(sink);

    // The wire of the same thing: StreamClose gets one StreamEnd, and the
    // later drop of the sink adds nothing.
    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    frame(&mut raw).await;
    let sink = link.pty().await;
    write_frame(&mut raw, FrameKind::StreamClose, 1, &[]).await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!(
        (h.kind, h.channel, payload.len()),
        (FrameKind::StreamEnd, 1, 0)
    );
    assert!(sink.send(PtyEvent::Data { chunk: "c".into() }).is_err());
    drop(sink);
    write_request(&mut raw, 2, &plain()).await;
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 2));
}

#[tokio::test]
async fn an_error_response_to_a_stream_request_still_ends_the_stream_once() {
    let link = StreamLink::refusing();
    let s = serve(link.clone());

    let client = connect(s.endpoint()).await;
    let (answer, mut rx) = client.request_stream(ensure_running(), false).unwrap();
    let response: Response = within("answer", answer).await;
    assert_eq!(response, Err("refused by the test".to_owned()));
    assert_eq!(within("end", rx.recv()).await, None);

    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    write_request(&mut raw, 2, &plain()).await;
    let (mut ends, mut responses) = (0, 0);
    while responses < 2 || ends < 1 {
        let (h, _) = frame(&mut raw).await;
        match h.kind {
            FrameKind::StreamEnd => {
                assert_eq!(h.channel, 1);
                ends += 1;
            }
            FrameKind::ResponseJson => responses += 1,
            other => panic!("unexpected {other:?}"),
        }
    }
    // Nothing else follows: the next request's response is the next frame.
    write_request(&mut raw, 3, &plain()).await;
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 3));
    assert_eq!((ends, responses), (1, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn send_works_from_a_plain_thread_and_from_inside_a_tokio_task() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let client = connect(s.endpoint()).await;
    let (answer, mut rx) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    let sink = std::sync::Arc::new(link.pty().await);

    let from_thread = std::sync::Arc::clone(&sink);
    std::thread::spawn(move || {
        from_thread
            .send(PtyEvent::Data {
                chunk: "thread".into(),
            })
            .unwrap();
    })
    .join()
    .unwrap();
    let from_task = std::sync::Arc::clone(&sink);
    tokio::spawn(async move {
        from_task
            .send(PtyEvent::Data {
                chunk: "task".into(),
            })
            .unwrap();
    })
    .await
    .unwrap();

    for want in ["thread", "task"] {
        let item = within("item", rx.recv()).await.unwrap();
        assert_eq!(
            decode_pty_event(item).unwrap(),
            PtyEvent::Data { chunk: want.into() }
        );
    }
}

#[tokio::test]
async fn a_second_stream_on_a_busy_channel_is_refused_and_the_first_keeps_working() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    frame(&mut raw).await;
    let sink = link.pty().await;

    write_request(&mut raw, 1, &ensure_running()).await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 1));
    let refused = response(h.kind, &payload);
    assert!(
        matches!(&refused, Err(e) if e.contains("already has")),
        "{refused:?}"
    );
    assert_eq!(link.call_count(), 1, "the handler never saw the second");

    sink.send(PtyEvent::Data {
        chunk: "still".into(),
    })
    .unwrap();
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::StreamBytes, 1));
    assert_eq!(payload, b"still");
    drop(sink);
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::StreamEnd, 1));
}

#[tokio::test]
async fn stream_close_for_an_unknown_channel_is_ignored() {
    let link = StreamLink::new();
    let s = serve(link.clone());
    let mut raw = raw_session(s.endpoint()).await;
    write_frame(&mut raw, FrameKind::StreamClose, 77, &[]).await;
    write_request(&mut raw, 2, &plain()).await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 2));
    assert_eq!(response(h.kind, &payload), Ok(Reply::Json(json!(null))));
    // Also a close that raced the end: the stream is gone, the close is not.
    write_request(&mut raw, 3, &ensure_running()).await;
    frame(&mut raw).await;
    drop(link.pty().await);
    let (h, _) = frame(&mut raw).await;
    assert_eq!(h.kind, FrameKind::StreamEnd);
    write_frame(&mut raw, FrameKind::StreamClose, 3, &[]).await;
    write_request(&mut raw, 4, &plain()).await;
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 4));
}
