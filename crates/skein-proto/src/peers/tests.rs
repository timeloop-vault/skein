use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;

fn pin<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, expected: &Value) {
    assert_eq!(&serde_json::to_value(value).unwrap(), expected);
    assert_eq!(
        &serde_json::from_value::<T>(expected.clone()).unwrap(),
        value
    );
}

#[test]
fn minted_is_pinned_and_hides_the_token() {
    let m = PeerMinted {
        credential_id: "c".into(),
        token: "secret-token".into(),
    };
    pin(&m, &json!({"credentialId": "c", "token": "secret-token"}));
    let shown = format!("{m:?}");
    assert!(!shown.contains("secret-token"), "{shown}");
    assert!(shown.contains("<redacted>"), "{shown}");
}

#[test]
fn peer_list_is_pinned() {
    let list = PeerList {
        peers: vec![
            PeerEntry {
                daemon_id: "d1".into(),
                label: "box".into(),
                direction: PeerDirection::Accepted,
                credential_id: Some("c".into()),
                minted_by_device_id: Some("dev".into()),
                state: PeerLinkState::Refused,
                reason: Some("revoked".into()),
                rooms_allowed: true,
                changed_ms: 5,
            },
            PeerEntry {
                daemon_id: "d2".into(),
                label: "nas".into(),
                direction: PeerDirection::Dialed,
                credential_id: None,
                minted_by_device_id: None,
                state: PeerLinkState::Live,
                reason: None,
                rooms_allowed: false,
                changed_ms: 6,
            },
        ],
    };
    pin(
        &list,
        &json!({"peers": [
            {"daemonId": "d1", "label": "box", "direction": "accepted", "credentialId": "c",
             "mintedByDeviceId": "dev", "state": "refused", "reason": "revoked",
             "roomsAllowed": true, "changedMs": 5},
            {"daemonId": "d2", "label": "nas", "direction": "dialed", "state": "live",
             "roomsAllowed": false, "changedMs": 6}
        ]}),
    );
}

#[test]
fn every_name_is_pinned() {
    use PeerChange as C;
    use PeerLinkState as S;
    for (state, name) in [
        (S::Connecting, "connecting"),
        (S::Live, "live"),
        (S::Offline, "offline"),
        (S::Paused, "paused"),
        (S::Incompatible, "incompatible"),
        (S::Refused, "refused"),
    ] {
        pin(&state, &json!(name));
    }
    for (change, name) in [
        (C::Linked, "linked"),
        (C::Unlinked, "unlinked"),
        (C::Paused, "paused"),
        (C::Resumed, "resumed"),
        (C::RoomsOn, "roomsOn"),
        (C::RoomsOff, "roomsOff"),
        (C::Minted, "minted"),
        (C::Revoked, "revoked"),
        (C::State, "state"),
    ] {
        pin(&change, &json!(name));
    }
    pin(&PeerDirection::Dialed, &json!("dialed"));
    pin(&PeerDirection::Accepted, &json!("accepted"));
}

#[test]
fn the_event_is_pinned() {
    assert_eq!(PEERS_CHANGED_EVENT, "skein://peers-changed");
    let full = PeersChanged {
        daemon_id: "d".into(),
        label: "box".into(),
        change: PeerChange::State,
        state: Some(PeerLinkState::Offline),
        reason: Some("no route".into()),
    };
    pin(
        &full,
        &json!({"daemonId": "d", "label": "box", "change": "state", "state": "offline",
            "reason": "no route"}),
    );
    pin(
        &PeersChanged {
            change: PeerChange::Linked,
            state: None,
            reason: None,
            ..full
        },
        &json!({"daemonId": "d", "label": "box", "change": "linked"}),
    );
}
