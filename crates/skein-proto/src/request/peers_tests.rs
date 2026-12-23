use serde_json::{Value, json};

use super::*;
use crate::peer::PeerRequest;

fn pin(r: &Request, expected: &Value) {
    assert_eq!(&serde_json::to_value(r).unwrap(), expected);
    let back: Request = serde_json::from_value(expected.clone()).unwrap();
    assert_eq!(&serde_json::to_value(&back).unwrap(), expected);
    assert_eq!(back.stream_kind(), None);
}

fn link() -> PeerLink {
    PeerLink {
        daemon_id: "d".into(),
        address: "box".into(),
        port: 7777,
        key_hash: "ab".into(),
        token: "secret-token".into(),
        label: "Box".into(),
    }
}

#[test]
fn peers_requests_are_pinned() {
    let cases = [
        (
            PeersRequest::Mint {
                peer_daemon_id: "d".into(),
                name: "laptop".into(),
            },
            "mint",
            json!({"type": "mint", "peerDaemonId": "d", "name": "laptop"}),
        ),
        (
            PeersRequest::Link(link()),
            "link",
            json!({"type": "link", "daemonId": "d", "address": "box", "port": 7777,
                "keyHash": "ab", "token": "secret-token", "label": "Box"}),
        ),
        (
            PeersRequest::Unlink {
                daemon_id: "d".into(),
            },
            "unlink",
            json!({"type": "unlink", "daemonId": "d"}),
        ),
        (
            PeersRequest::SetEnabled {
                daemon_id: "d".into(),
                enabled: false,
            },
            "setEnabled",
            json!({"type": "setEnabled", "daemonId": "d", "enabled": false}),
        ),
        (PeersRequest::List, "list", json!({"type": "list"})),
        (
            PeersRequest::SetRooms {
                daemon_id: "d".into(),
                allowed: true,
            },
            "setRooms",
            json!({"type": "setRooms", "daemonId": "d", "allowed": true}),
        ),
        (
            PeersRequest::Revoke {
                daemon_id: "d".into(),
                credential_id: None,
            },
            "revoke",
            json!({"type": "revoke", "daemonId": "d"}),
        ),
        (
            PeersRequest::Revoke {
                daemon_id: "d".into(),
                credential_id: Some("c".into()),
            },
            "revoke",
            json!({"type": "revoke", "daemonId": "d", "credentialId": "c"}),
        ),
    ];
    for (r, name, v) in cases {
        let r = Request::Peers(r);
        assert_eq!(r.name(), format!("peers.{name}"));
        pin(&r, &json!({"group": "peers", "request": v}));
    }
}

#[test]
fn peer_requests_travel_in_the_peer_group() {
    let r = Request::Peer(PeerRequest::ListRooms {});
    assert_eq!(r.name(), "peer.listRooms");
    pin(
        &r,
        &json!({"group": "peer", "request": {"type": "listRooms"}}),
    );
}

#[test]
fn debug_hides_the_link_token() {
    for shown in [
        format!("{:?}", link()),
        format!("{:?}", Request::Peers(PeersRequest::Link(link()))),
    ] {
        assert!(!shown.contains("secret-token"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }
}
