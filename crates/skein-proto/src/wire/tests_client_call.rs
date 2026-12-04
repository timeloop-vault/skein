// Golden tests for the daemon-to-client call frames (#797).

use serde_json::json;

use super::*;
use crate::request::{Reply, Response};

#[test]
fn call_kind_bytes_are_pinned() {
    assert_eq!(FrameKind::ClientCall as u8, 0x40);
    assert_eq!(FrameKind::ClientReplyJson as u8, 0x41);
    assert_eq!(FrameKind::ClientReplyBytes as u8, 0x42);
    for (b, k) in [
        (0x40, FrameKind::ClientCall),
        (0x41, FrameKind::ClientReplyJson),
        (0x42, FrameKind::ClientReplyBytes),
    ] {
        assert_eq!(FrameKind::try_from(b).unwrap(), k);
        let h = FrameHeader::new(k, 9, 3);
        assert_eq!(FrameHeader::decode(&h.encode()).unwrap(), h);
    }
    assert!(FrameKind::try_from(0x43).is_err());
}

#[test]
fn client_call_json_is_pinned() {
    let agent = ClientCall::Agent {
        id: "a1".into(),
        kind: "design.state".into(),
        args: json!({"k": 1}),
    };
    let literal = r#"{"call":"agent","id":"a1","kind":"design.state","args":{"k":1}}"#;
    assert_eq!(serde_json::to_string(&agent).unwrap(), literal);
    assert_eq!(serde_json::from_str::<ClientCall>(literal).unwrap(), agent);

    let capture = ClientCall::Capture {
        rect: CaptureRect {
            x: 1.0,
            y: 2.5,
            width: 300.0,
            height: 400.0,
        },
        scale: 2.0,
    };
    let literal =
        r#"{"call":"capture","rect":{"x":1.0,"y":2.5,"width":300.0,"height":400.0},"scale":2.0}"#;
    assert_eq!(serde_json::to_string(&capture).unwrap(), literal);
    assert_eq!(
        serde_json::from_str::<ClientCall>(literal).unwrap(),
        capture
    );
}

#[test]
fn client_reply_envelopes_are_pinned() {
    let ok: Response = Ok(Reply::Json(json!({"a": 1})));
    let (k, p) = encode_client_reply(&ok);
    assert_eq!(k, FrameKind::ClientReplyJson);
    assert_eq!(p, br#"{"ok":{"a":1}}"#);
    assert_eq!(decode_client_reply(k, &p).unwrap(), ok);

    let err: Response = Err("nope".into());
    let (k, p) = encode_client_reply(&err);
    assert_eq!(k, FrameKind::ClientReplyJson);
    assert_eq!(p, br#"{"err":"nope"}"#);
    assert_eq!(decode_client_reply(k, &p).unwrap(), err);

    let bytes: Response = Ok(Reply::Bytes(vec![1, 2, 3]));
    let (k, p) = encode_client_reply(&bytes);
    assert_eq!(k, FrameKind::ClientReplyBytes);
    assert_eq!(p, [1, 2, 3]);
    assert_eq!(decode_client_reply(k, &p).unwrap(), bytes);

    assert!(matches!(
        decode_client_reply(FrameKind::ResponseJson, b"{}"),
        Err(WireError::WrongKind(FrameKind::ResponseJson))
    ));
}

#[test]
fn capability_mapping() {
    let call = |kind: &str| ClientCall::Agent {
        id: "i".into(),
        kind: kind.into(),
        args: json!(null),
    };
    assert_eq!(call("design.state").capability(), Some(Capability::Design));
    assert_eq!(call("design.show").capability(), Some(Capability::Design));
    assert_eq!(
        call("files.dirty").capability(),
        Some(Capability::FilesDirty)
    );
    assert_eq!(call("files.other").capability(), None);
    assert_eq!(call("designer").capability(), None);
    assert_eq!(
        ClientCall::Capture {
            rect: CaptureRect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0
            },
            scale: 1.0
        }
        .capability(),
        Some(Capability::Capture)
    );
    assert_eq!(agent_capability("design."), Some(Capability::Design));
    assert_eq!(agent_capability(""), None);
}

fn png_header(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v
}

#[test]
fn png_size_reads_the_ihdr() {
    assert_eq!(png_size(&png_header(640, 480)), Some((640, 480)));
}

#[test]
fn png_size_rejects_short_and_foreign_buffers() {
    assert_eq!(png_size(&png_header(1, 1)[..23]), None);
    assert_eq!(png_size(&[]), None);
    let mut bad_sig = png_header(1, 1);
    bad_sig[1] = b'X';
    assert_eq!(png_size(&bad_sig), None);
    let mut bad_chunk = png_header(1, 1);
    bad_chunk[12..16].copy_from_slice(b"IDAT");
    assert_eq!(png_size(&bad_chunk), None);
}
