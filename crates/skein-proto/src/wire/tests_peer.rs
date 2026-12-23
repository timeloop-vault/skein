// Golden tests for the daemon-link additions to hello and client calls (#1107).

use super::*;
use crate::peer::PeerRequest;

#[test]
fn a_peer_hello_names_its_daemon() {
    let mut hello = Hello::new(ClientKind::Daemon, vec![Capability::Peer]);
    assert_eq!(hello.daemon_id, None);
    let literal = r#"{"protoVersion":17,"clientKind":"daemon","capabilities":["peer"]}"#;
    assert_eq!(serde_json::to_string(&hello).unwrap(), literal);
    assert_eq!(parse_hello(literal.as_bytes()).unwrap(), hello);
    hello.daemon_id = Some("d-1".into());
    let literal =
        r#"{"protoVersion":17,"clientKind":"daemon","capabilities":["peer"],"daemonId":"d-1"}"#;
    assert_eq!(serde_json::to_string(&hello).unwrap(), literal);
    assert_eq!(parse_hello(literal.as_bytes()).unwrap(), hello);
}

#[test]
fn a_refusal_may_carry_a_code() {
    // The form without a code is pinned in `tests.rs`.
    let reply = HelloReply::Refused {
        proto_version: 17,
        client_proto_version: 17,
        message: "nope".into(),
        code: Some("self_link".into()),
    };
    let literal = r#"{"status":"refused","protoVersion":17,"clientProtoVersion":17,"message":"nope","code":"self_link"}"#;
    assert_eq!(serde_json::to_string(&reply).unwrap(), literal);
    assert_eq!(parse_hello_reply(literal.as_bytes()).unwrap(), reply);
}

#[test]
fn a_peer_call_is_pinned_and_needs_the_peer_capability() {
    let call = ClientCall::Peer {
        request: PeerRequest::GetRoom {
            room_id: "s1".into(),
        },
    };
    let literal = r#"{"call":"peer","request":{"type":"getRoom","roomId":"s1"}}"#;
    assert_eq!(serde_json::to_string(&call).unwrap(), literal);
    assert_eq!(serde_json::from_str::<ClientCall>(literal).unwrap(), call);
    assert_eq!(call.capability(), Some(Capability::Peer));
    for kind in ["design.state", "files.dirty", "peer", "peer.listRooms"] {
        assert_ne!(agent_capability(kind), Some(Capability::Peer), "{kind}");
    }
}
