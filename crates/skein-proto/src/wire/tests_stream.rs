// Golden tests for the stream and subscription wire forms (#796).

use serde_json::json;

use super::*;
use crate::events::LoggedEvent;
use crate::request::{
    DesignRequest, GitRequest, HarnessEventsRequest, Request, RoomsRequest, RunnerRequest,
    StructuredRequest,
};
use crate::streams::{ClaudeEvent, OpencodeEvent, PtyEvent};

fn req(v: serde_json::Value) -> Request {
    serde_json::from_value(v).unwrap()
}

#[test]
fn subscribe_json_is_pinned() {
    let s = Subscribe {
        instance_id: "i".into(),
        since: 7,
    };
    let literal = r#"{"instanceId":"i","since":7}"#;
    assert_eq!(serde_json::to_string(&s).unwrap(), literal);
    assert_eq!(serde_json::from_str::<Subscribe>(literal).unwrap(), s);
}

#[test]
fn event_payload_is_pinned() {
    let e = LoggedEvent {
        seq: 5,
        event: "skein://x".into(),
        payload: r#"{"seq":5}"#.into(),
    };
    let literal = r#"{"seq":5,"event":"skein://x","payload":"{\"seq\":5}"}"#;
    assert_eq!(serde_json::to_string(&e).unwrap(), literal);
    assert_eq!(serde_json::from_str::<LoggedEvent>(literal).unwrap(), e);
}

#[test]
fn pty_items_are_pinned() {
    let data = encode_pty_event(&PtyEvent::Data {
        chunk: "a\u{1b}[0m é".into(),
    });
    assert_eq!(data, StreamItem::Bytes("a\u{1b}[0m é".as_bytes().to_vec()));
    assert_eq!(data.kind(), FrameKind::StreamBytes);

    let exit = encode_pty_event(&PtyEvent::Exit { code: Some(0) });
    assert_eq!(
        exit,
        StreamItem::Json(br#"{"kind":"exit","code":0}"#.to_vec())
    );
    assert_eq!(exit.kind(), FrameKind::StreamJson);

    let grid = encode_pty_event(&PtyEvent::Grid { rows: 24, cols: 80 });
    assert_eq!(
        grid,
        StreamItem::Json(br#"{"kind":"grid","rows":24,"cols":80}"#.to_vec())
    );
}

#[test]
fn pty_items_round_trip() {
    for e in [
        PtyEvent::Data { chunk: "x".into() },
        PtyEvent::Data {
            chunk: String::new(),
        },
        PtyEvent::Exit { code: None },
        PtyEvent::Grid { rows: 1, cols: 2 },
    ] {
        assert_eq!(decode_pty_event(encode_pty_event(&e)).unwrap(), e);
    }
    // A JSON item that is a Data event is fine too.
    let j = StreamItem::Json(br#"{"kind":"data","chunk":"hi"}"#.to_vec());
    assert_eq!(
        decode_pty_event(j).unwrap(),
        PtyEvent::Data { chunk: "hi".into() }
    );
}

#[test]
fn pty_bytes_must_be_utf8() {
    assert!(matches!(
        decode_pty_event(StreamItem::Bytes(vec![0xff, 0xfe])),
        Err(WireError::BadUtf8)
    ));
    assert!(matches!(
        decode_pty_event(StreamItem::Json(b"nope".to_vec())),
        Err(WireError::BadJson(_))
    ));
}

#[test]
fn json_items_round_trip() {
    let unit = encode_json_item(&()).unwrap();
    assert_eq!(unit, StreamItem::Json(b"null".to_vec()));
    decode_json_item::<()>(unit).unwrap();

    let c = ClaudeEvent::ToolUseStart {
        name: "Bash".into(),
    };
    let item = encode_json_item(&c).unwrap();
    assert_eq!(
        item,
        StreamItem::Json(br#"{"kind":"tool_use_start","name":"Bash"}"#.to_vec())
    );
    let back = decode_json_item::<ClaudeEvent>(item).unwrap();
    assert_eq!(
        serde_json::to_string(&back).unwrap(),
        serde_json::to_string(&c).unwrap()
    );

    let o = OpencodeEvent::SessionIdle;
    let item = encode_json_item(&o).unwrap();
    assert_eq!(
        item,
        StreamItem::Json(br#"{"kind":"session_idle"}"#.to_vec())
    );
    let back = decode_json_item::<OpencodeEvent>(item).unwrap();
    assert_eq!(
        serde_json::to_string(&back).unwrap(),
        serde_json::to_string(&o).unwrap()
    );

    assert!(matches!(
        decode_json_item::<()>(StreamItem::Bytes(vec![1])),
        Err(WireError::UnexpectedBytes)
    ));
}

#[test]
fn stream_item_frames() {
    for item in [
        StreamItem::Json(b"1".to_vec()),
        StreamItem::Bytes(vec![0, 1]),
    ] {
        let kind = item.kind();
        let payload = item.clone().into_payload();
        assert_eq!(StreamItem::from_frame(kind, payload).unwrap(), item);
    }
    assert!(matches!(
        StreamItem::from_frame(FrameKind::Event, vec![]),
        Err(WireError::WrongKind(FrameKind::Event))
    ));
}

#[test]
fn stream_kind_table() {
    let some = [
        (
            req(json!({"group":"runner","request":{"type":"ensureRunning",
                "roomId":"r","harnessId":"h","rows":24,"cols":80,"envProfile":null,
                "expectCmd":null,"expectLaunch":null,"runShell":null}})),
            StreamKind::Pty,
        ),
        (
            req(
                json!({"group":"harnessEvents","request":{"type":"claudeAttach",
                "harnessId":"h","roomId":"r","sessionId":"s","cwd":"/","freshProcess":false}}),
            ),
            StreamKind::Claude,
        ),
        (
            req(
                json!({"group":"harnessEvents","request":{"type":"opencodeAttach",
                "harnessId":"h","roomId":"r","cwd":"/","port":1,"sessionId":null,
                "sidecarGeneration":null}}),
            ),
            StreamKind::Opencode,
        ),
        (
            Request::Git(GitRequest::WatchStart {
                path: "/".into(),
                skip_ignored: None,
            }),
            StreamKind::Unit,
        ),
        (
            Request::Git(GitRequest::HeadWatchStart { path: "/".into() }),
            StreamKind::Unit,
        ),
        (
            Request::Design(DesignRequest::WatchStart {
                room_id: "r".into(),
            }),
            StreamKind::Unit,
        ),
        (
            Request::Structured(StructuredRequest::Attach {
                harness_id: "h".into(),
            }),
            StreamKind::Structured,
        ),
    ];
    for (r, kind) in &some {
        assert_eq!(r.stream_kind(), Some(*kind), "{}", r.name());
    }
    let none = [
        Request::Rooms(RoomsRequest::Load),
        Request::Git(GitRequest::WatchStop { id: "w".into() }),
        Request::Git(GitRequest::IsRepo { path: "/".into() }),
        Request::Runner(RunnerRequest::Stop {
            harness_id: "h".into(),
        }),
        Request::HarnessEvents(HarnessEventsRequest::ClaudeDetach {
            harness_id: "h".into(),
        }),
        Request::Design(DesignRequest::ListEntries {
            room_id: "r".into(),
        }),
        Request::Structured(StructuredRequest::Detach {
            harness_id: "h".into(),
            attach_id: 1,
        }),
        Request::Structured(StructuredRequest::CancelTurn {
            harness_id: "h".into(),
        }),
    ];
    for r in &none {
        assert_eq!(r.stream_kind(), None, "{}", r.name());
    }
}
