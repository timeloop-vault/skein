// Golden tests for the socket wire contract (#795). Every expected literal
// below IS the wire form: changing one is a wire change and needs a
// `PROTO_VERSION` bump.

use std::path::Path;

use serde_json::json;

use super::endpoint::{fnv1a64, pipe_name, socket_path};
use super::*;
use crate::PROTO_VERSION;
use crate::request::{Reply, Request, RoomsRequest};

// ---- header ----

#[test]
fn header_encodes_to_literal_big_endian_bytes() {
    let h = FrameHeader::new(FrameKind::Request, 0x0102_0304, 0x0000_0506);
    assert_eq!(
        h.encode(),
        [0x10, 0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x05, 0x06]
    );
    let h = FrameHeader::new(FrameKind::ResponseBytes, 1, 0x0400_0000);
    assert_eq!(
        h.encode(),
        [0x12, 0x00, 0x00, 0x00, 0x01, 0x04, 0x00, 0x00, 0x00]
    );
}

#[test]
fn header_decode_round_trips() {
    for kind in [
        FrameKind::Hello,
        FrameKind::HelloReply,
        FrameKind::Request,
        FrameKind::ResponseJson,
        FrameKind::ResponseBytes,
        FrameKind::RequestNow,
        FrameKind::StreamJson,
        FrameKind::StreamBytes,
        FrameKind::StreamEnd,
        FrameKind::StreamClose,
        FrameKind::Subscribe,
        FrameKind::Event,
    ] {
        let h = FrameHeader::new(kind, 0xdead_beef, 1234);
        assert_eq!(FrameHeader::decode(&h.encode()).unwrap(), h);
    }
}

#[test]
fn header_decodes_a_literal() {
    let b = [0x11, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2a];
    let h = FrameHeader::decode(&b).unwrap();
    assert_eq!(h, FrameHeader::new(FrameKind::ResponseJson, 256, 42));
}

#[test]
fn frame_kind_values_are_pinned() {
    assert_eq!(FrameKind::Hello as u8, 0x01);
    assert_eq!(FrameKind::HelloReply as u8, 0x02);
    assert_eq!(FrameKind::Request as u8, 0x10);
    assert_eq!(FrameKind::ResponseJson as u8, 0x11);
    assert_eq!(FrameKind::ResponseBytes as u8, 0x12);
    assert_eq!(HEADER_LEN, 9);
    for (byte, kind) in [
        (0x01, FrameKind::Hello),
        (0x02, FrameKind::HelloReply),
        (0x10, FrameKind::Request),
        (0x11, FrameKind::ResponseJson),
        (0x12, FrameKind::ResponseBytes),
        (0x20, FrameKind::RequestNow),
        (0x21, FrameKind::StreamJson),
        (0x22, FrameKind::StreamBytes),
        (0x23, FrameKind::StreamEnd),
        (0x24, FrameKind::StreamClose),
        (0x30, FrameKind::Subscribe),
        (0x31, FrameKind::Event),
    ] {
        assert_eq!(kind as u8, byte);
        assert_eq!(FrameKind::try_from(byte).unwrap(), kind);
    }
}

#[test]
fn unknown_kind_is_an_error() {
    for byte in [0x00, 0x03, 0x0f, 0x13, 0x1f, 0x25, 0x2f, 0x32, 0xff] {
        assert!(matches!(
            FrameKind::try_from(byte),
            Err(WireError::UnknownKind(b)) if b == byte
        ));
    }
    let b = [0x25, 0, 0, 0, 1, 0, 0, 0, 0];
    assert!(matches!(
        FrameHeader::decode(&b),
        Err(WireError::UnknownKind(0x25))
    ));
}

#[test]
fn limits_are_pinned() {
    assert_eq!(MAX_FRAME_LEN, 67_108_864);
    assert_eq!(MAX_HELLO_LEN, 65_536);
}

#[test]
fn length_over_the_frame_limit_is_an_error() {
    let ok = FrameHeader::new(FrameKind::Request, 1, MAX_FRAME_LEN);
    assert_eq!(FrameHeader::decode(&ok.encode()).unwrap(), ok);
    for kind in [
        FrameKind::Request,
        FrameKind::ResponseJson,
        FrameKind::ResponseBytes,
    ] {
        let h = FrameHeader::new(kind, 1, MAX_FRAME_LEN + 1);
        assert!(matches!(
            FrameHeader::decode(&h.encode()),
            Err(WireError::FrameTooLong { len, limit, .. })
                if len == MAX_FRAME_LEN + 1 && limit == MAX_FRAME_LEN
        ));
    }
}

#[test]
fn hello_kinds_have_the_smaller_limit() {
    for kind in [FrameKind::Hello, FrameKind::HelloReply] {
        let ok = FrameHeader::new(kind, 0, MAX_HELLO_LEN);
        assert_eq!(FrameHeader::decode(&ok.encode()).unwrap(), ok);
        let h = FrameHeader::new(kind, 0, MAX_HELLO_LEN + 1);
        assert!(matches!(
            FrameHeader::decode(&h.encode()),
            Err(WireError::FrameTooLong { limit, .. }) if limit == MAX_HELLO_LEN
        ));
    }
    // The same length is fine on a Request.
    let h = FrameHeader::new(FrameKind::Request, 1, MAX_HELLO_LEN + 1);
    assert_eq!(FrameHeader::decode(&h.encode()).unwrap(), h);
}

// ---- hello JSON ----

#[test]
fn hello_json_is_pinned() {
    let hello = Hello::new(ClientKind::App, vec![Capability::Design]);
    let literal = r#"{"protoVersion":19,"clientKind":"app","capabilities":["design"]}"#;
    assert_eq!(serde_json::to_string(&hello).unwrap(), literal);
    assert_eq!(parse_hello(literal.as_bytes()).unwrap(), hello);
    assert_eq!(PROTO_VERSION, 19);
    assert_eq!(hello.proto_version, PROTO_VERSION);
}

#[test]
fn hello_names_every_kind_and_capability() {
    let hello = Hello::new(
        ClientKind::Tray,
        vec![
            Capability::Design,
            Capability::Capture,
            Capability::FilesDirty,
        ],
    );
    let literal = r#"{"protoVersion":19,"clientKind":"tray","capabilities":["design","capture","filesDirty"]}"#;
    assert_eq!(serde_json::to_string(&hello).unwrap(), literal);
    assert_eq!(parse_hello(literal.as_bytes()).unwrap(), hello);
    let cli = Hello::new(ClientKind::Cli, vec![]);
    let literal = r#"{"protoVersion":19,"clientKind":"cli","capabilities":[]}"#;
    assert_eq!(serde_json::to_string(&cli).unwrap(), literal);
    // capabilities may be absent
    let parsed = parse_hello(br#"{"protoVersion":19,"clientKind":"cli"}"#).unwrap();
    assert_eq!(parsed, cli);
}

#[test]
fn hello_reply_ok_json_is_pinned() {
    let reply = HelloReply::Ok {
        proto_version: 6,
        build: "0.2.9".into(),
        instance_id: "abc123".into(),
        daemon_id: "d-1".into(),
        host_name: "box".into(),
        os: None,
    };
    let literal = r#"{"status":"ok","protoVersion":6,"build":"0.2.9","instanceId":"abc123","daemonId":"d-1","hostName":"box"}"#;
    assert_eq!(serde_json::to_string(&reply).unwrap(), literal);
    assert_eq!(parse_hello_reply(literal.as_bytes()).unwrap(), reply);
}

fn reply_os(literal: &str) -> Option<HostOs> {
    match parse_hello_reply(literal.as_bytes()).unwrap() {
        HelloReply::Ok { os, .. } => os,
        refused @ HelloReply::Refused { .. } => panic!("{refused:?}"),
    }
}

#[test]
fn hello_reply_without_os_is_unknown() {
    let older = r#"{"status":"ok","protoVersion":18,"build":"b","instanceId":"i"}"#;
    assert_eq!(reply_os(older), None);
}

#[test]
fn hello_reply_os_round_trips() {
    let reply = HelloReply::Ok {
        proto_version: 18,
        build: "b".into(),
        instance_id: "i".into(),
        daemon_id: "d".into(),
        host_name: "h".into(),
        os: Some(HostOs::Windows),
    };
    let literal = r#"{"status":"ok","protoVersion":18,"build":"b","instanceId":"i","daemonId":"d","hostName":"h","os":"windows"}"#;
    assert_eq!(serde_json::to_string(&reply).unwrap(), literal);
    assert_eq!(parse_hello_reply(literal.as_bytes()).unwrap(), reply);
}

#[test]
fn hello_reply_unknown_os_is_other() {
    let newer = r#"{"status":"ok","protoVersion":18,"build":"b","instanceId":"i","os":"plan9"}"#;
    assert_eq!(reply_os(newer), Some(HostOs::Other));
}

#[test]
fn hello_reply_refused_json_is_pinned() {
    let reply = HelloReply::Refused {
        proto_version: 6,
        client_proto_version: 7,
        message: "nope".into(),
        code: None,
    };
    let literal =
        r#"{"status":"refused","protoVersion":6,"clientProtoVersion":7,"message":"nope"}"#;
    assert_eq!(serde_json::to_string(&reply).unwrap(), literal);
    assert_eq!(parse_hello_reply(literal.as_bytes()).unwrap(), reply);
}

#[test]
fn peek_works_where_the_full_hello_does_not() {
    let future = br#"{"protoVersion":6,"clientKind":"hologram","capabilities":["telepathy"],"extra":{"a":1}}"#;
    assert_eq!(peek_proto_version(future).unwrap(), 6);
    assert!(parse_hello(future).is_err());
}

#[test]
fn peek_works_on_a_future_hello_reply() {
    let future = br#"{"status":"quantum","protoVersion":9,"newField":[1,2,3]}"#;
    assert_eq!(peek_proto_version(future).unwrap(), 9);
    assert!(parse_hello_reply(future).is_err());
}

#[test]
fn peek_rejects_payloads_without_a_version() {
    assert!(matches!(
        peek_proto_version(b"not json"),
        Err(WireError::BadJson(_))
    ));
    assert!(matches!(
        peek_proto_version(br#"{"clientKind":"app"}"#),
        Err(WireError::BadJson(_))
    ));
    assert!(matches!(
        peek_proto_version(br#"{"protoVersion":"1"}"#),
        Err(WireError::BadJson(_))
    ));
}

#[test]
fn refusal_names_both_versions() {
    let m = refused_message(2, 4242);
    assert!(m.contains('2') && m.contains("4242"), "{m}");
    let m = refused_message(31337, 2);
    assert!(m.contains("31337") && m.contains('2'), "{m}");
}

#[test]
fn refused_reply_carries_the_daemons_version() {
    let HelloReply::Refused {
        proto_version,
        client_proto_version,
        message,
        code,
    } = refused_reply(77)
    else {
        panic!("not refused");
    };
    assert_eq!(proto_version, PROTO_VERSION);
    assert_eq!(client_proto_version, 77);
    assert_eq!(message, refused_message(PROTO_VERSION, 77));
    assert!(message.contains("77"));
    assert_eq!(code, None);
}

// ---- requests and responses ----

#[test]
fn request_json_is_pinned() {
    let load = Request::Rooms(RoomsRequest::Load);
    let literal = r#"{"group":"rooms","request":{"type":"load"}}"#;
    assert_eq!(serde_json::to_string(&load).unwrap(), literal);
    assert!(matches!(
        serde_json::from_str::<Request>(literal).unwrap(),
        Request::Rooms(RoomsRequest::Load)
    ));

    let execute = Request::Rooms(RoomsRequest::Execute {
        client_id: "c1".into(),
        commands: vec![],
    });
    let literal = r#"{"group":"rooms","request":{"type":"execute","clientId":"c1","commands":[]}}"#;
    assert_eq!(serde_json::to_string(&execute).unwrap(), literal);
    let back: Request = serde_json::from_str(literal).unwrap();
    assert_eq!(back.name(), "rooms.execute");
}

#[test]
fn ok_envelope_is_pinned() {
    let (kind, payload) = encode_response(&Ok(Reply::Json(json!({"n": 3}))));
    assert_eq!(kind, FrameKind::ResponseJson);
    assert_eq!(payload, br#"{"ok":{"n":3}}"#);
    let (_, payload) = encode_response(&Ok(Reply::Json(json!(null))));
    assert_eq!(payload, br#"{"ok":null}"#);
    assert_eq!(
        decode_response(FrameKind::ResponseJson, br#"{"ok":{"n":3}}"#).unwrap(),
        Ok(Reply::Json(json!({"n": 3})))
    );
    assert_eq!(
        decode_response(FrameKind::ResponseJson, br#"{"ok":null}"#).unwrap(),
        Ok(Reply::Json(json!(null)))
    );
}

#[test]
fn err_envelope_is_pinned() {
    let (kind, payload) = encode_response(&Err("no such room".into()));
    assert_eq!(kind, FrameKind::ResponseJson);
    assert_eq!(payload, br#"{"err":"no such room"}"#);
    assert_eq!(
        decode_response(FrameKind::ResponseJson, br#"{"err":"no such room"}"#).unwrap(),
        Err("no such room".to_string())
    );
}

#[test]
fn bytes_reply_is_a_raw_frame() {
    // Not UTF-8, not JSON.
    let raw = vec![0x89, b'P', b'N', b'G', 0x00, 0xff, 0xfe, 0x80];
    let (kind, payload) = encode_response(&Ok(Reply::Bytes(raw.clone())));
    assert_eq!(kind, FrameKind::ResponseBytes);
    assert_eq!(payload, raw);
    assert_eq!(
        decode_response(FrameKind::ResponseBytes, &raw).unwrap(),
        Ok(Reply::Bytes(raw))
    );
    let (kind, payload) = encode_response(&Ok(Reply::Bytes(vec![])));
    assert_eq!((kind, payload.len()), (FrameKind::ResponseBytes, 0));
}

#[test]
fn decode_response_rejects_non_response_kinds() {
    for kind in [
        FrameKind::Hello,
        FrameKind::HelloReply,
        FrameKind::Request,
        FrameKind::RequestNow,
        FrameKind::StreamJson,
        FrameKind::StreamBytes,
        FrameKind::StreamEnd,
        FrameKind::StreamClose,
        FrameKind::Subscribe,
        FrameKind::Event,
    ] {
        assert!(matches!(
            decode_response(kind, br#"{"ok":1}"#),
            Err(WireError::WrongKind(k)) if k == kind
        ));
    }
}

#[test]
fn malformed_envelopes_are_bad_json() {
    for payload in [
        &b"not json"[..],
        b"",
        b"[1,2]",
        b"42",
        b"{}",
        br#"{"err":5}"#,
        br#"{"other":1}"#,
    ] {
        assert!(
            matches!(
                decode_response(FrameKind::ResponseJson, payload),
                Err(WireError::BadJson(_))
            ),
            "{}",
            String::from_utf8_lossy(payload)
        );
    }
}

// ---- endpoint ----

#[test]
fn fnv1a64_matches_the_published_vectors() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn pipe_name_is_pinned() {
    let dir = Path::new("/home/u/.local/share/skein");
    assert_eq!(
        pipe_name("com.timeloop-vault.skein", dir),
        r"\\.\pipe\com.timeloop-vault.skein.skeind.a68a8354f5a6094a"
    );
    assert_eq!(
        pipe_name("com.timeloop-vault.skein.dev", Path::new("/other/dir")),
        r"\\.\pipe\com.timeloop-vault.skein.dev.skeind.af6a180f192de558"
    );
}

#[test]
fn different_data_dirs_give_different_pipes() {
    let a = pipe_name("id", Path::new("/data/a"));
    let b = pipe_name("id", Path::new("/data/b"));
    assert_ne!(a, b);
    assert_eq!(a, pipe_name("id", Path::new("/data/a")));
}

#[test]
fn socket_path_is_pinned() {
    assert_eq!(
        socket_path(Path::new("/data/skein")),
        Path::new("/data/skein").join("run").join("skeind.sock")
    );
    assert!(socket_path(Path::new("/d")).ends_with("run/skeind.sock"));
}

#[test]
fn for_profile_picks_the_os_form() {
    let dir = Path::new("/home/u/.local/share/skein");
    let ep = Endpoint::for_profile("com.timeloop-vault.skein", dir);
    #[cfg(windows)]
    assert_eq!(
        ep,
        Endpoint::Pipe(r"\\.\pipe\com.timeloop-vault.skein.skeind.a68a8354f5a6094a".into())
    );
    #[cfg(not(windows))]
    assert_eq!(
        ep,
        Endpoint::Socket(
            std::path::PathBuf::from(dir)
                .join("run")
                .join("skeind.sock")
        )
    );
}

#[test]
fn remote_endpoint_never_prints_its_token() {
    let ep = Endpoint::Remote(crate::wire::RemoteEndpoint {
        addr: "host.example:7443".into(),
        key_hash: "ab".repeat(32),
        token: "s3cret-device-token".into(),
    });
    let debug = format!("{ep:?}");
    assert!(!debug.contains("s3cret"), "{debug}");
    assert!(debug.contains("host.example:7443") && debug.contains("<redacted>"));
    let shown = ep.to_string();
    assert_eq!(shown, "wss://host.example:7443/ws");
    assert!(!shown.contains("s3cret"));
}
