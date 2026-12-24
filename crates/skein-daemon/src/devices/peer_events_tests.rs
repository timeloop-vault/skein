//! What `skein://peers-changed` says about accepted credentials (#1109).

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::peers::PEERS_CHANGED_EVENT;

use super::*;
use crate::db::test_support::fresh_db;
use crate::event_sink::EventSink;

const T0: i64 = 1_000_000;
const OWN: &str = "aaaaaaaa-1111-1111-1111-111111111111";
const PEER: &str = "bbbbbbbb-2222-2222-2222-222222222222";
const OTHER: &str = "cccccccc-3333-3333-3333-333333333333";

/// No event.
const NONE: [Value; 0] = [];

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<(String, String)>>,
    fail: bool,
}

impl EventSink for Recorder {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        self.events.lock().push((event.to_owned(), payload));
        if self.fail {
            return Err("no transport".to_owned());
        }
        Ok(())
    }
}

impl Recorder {
    /// The payloads since the last call, every one a `peers-changed`.
    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.events.lock())
            .into_iter()
            .map(|(event, payload)| {
                assert_eq!(event, PEERS_CHANGED_EVENT);
                serde_json::from_str(&payload).unwrap()
            })
            .collect()
    }
}

fn setup() -> (tempfile::TempDir, Devices, Arc<Recorder>) {
    let (dir, db) = fresh_db();
    let devices = Devices::new(Arc::new(db));
    let sink = Arc::new(Recorder::default());
    devices.set_event_sink(sink.clone());
    (dir, devices, sink)
}

fn mint(d: &Devices, peer: &str, name: &str, device: Option<&str>) -> MintedPeer {
    d.mint_peer(OWN, peer, name, device, T0).unwrap()
}

fn pair(d: &Devices, expires_in_secs: Option<u64>) -> String {
    let o = d.open_pairing(None, expires_in_secs, T0).unwrap();
    d.redeem(o.code.expose(), None, T0).unwrap().device_id
}

fn event(peer: &str, label: &str, change: &str) -> Value {
    json!({ "daemonId": peer, "label": label, "change": change })
}

#[test]
fn a_mint_says_minted_only_also_when_it_replaces() {
    let (_dir, d, sink) = setup();
    let first = mint(&d, PEER, "lap\ntop", None);
    let raw = sink.events.lock()[0].1.clone();
    assert!(!raw.contains(first.token.expose()));
    assert_eq!(sink.take(), [event(PEER, "lap top", "minted")]);
    mint(&d, PEER, "desk", None);
    assert_eq!(sink.take(), [event(PEER, "desk", "minted")]);
    assert!(d.mint_peer(OWN, OWN, "me", None, T0).is_err());
    assert!(d.mint_peer(OWN, PEER, "x", Some("no-such"), T0).is_err());
    assert_eq!(sink.take(), NONE);
}

#[test]
fn the_rooms_switch_says_only_a_change() {
    let (_dir, d, sink) = setup();
    mint(&d, PEER, "laptop", None);
    sink.take();
    d.set_peer_rooms(PEER, false, T0).unwrap();
    assert_eq!(sink.take(), NONE);
    d.set_peer_rooms(PEER, true, T0).unwrap();
    assert_eq!(sink.take(), [event(PEER, "laptop", "roomsOn")]);
    d.set_peer_rooms(PEER, true, T0).unwrap();
    assert_eq!(sink.take(), NONE);
    d.set_peer_rooms(PEER, false, T0).unwrap();
    assert_eq!(sink.take(), [event(PEER, "laptop", "roomsOff")]);
    assert!(d.set_peer_rooms(OTHER, true, T0).is_err());
    assert_eq!(sink.take(), NONE);
}

#[test]
fn revoking_a_peer_says_revoked_once() {
    let (_dir, d, sink) = setup();
    let m = mint(&d, PEER, "laptop", None);
    let replacement = mint(&d, PEER, "desk", None);
    sink.take();
    // The replaced credential is inactive already.
    d.revoke_peer(PEER, Some(&m.credential_id), T0).unwrap();
    assert_eq!(sink.take(), NONE);
    d.revoke_peer(PEER, None, T0).unwrap();
    let raw = sink.events.lock()[0].1.clone();
    assert!(!raw.contains(replacement.token.expose()));
    assert_eq!(sink.take(), [event(PEER, "desk", "revoked")]);
    d.revoke_peer(PEER, None, T0).unwrap();
    assert!(d.revoke_peer(OTHER, None, T0).is_err());
    assert_eq!(sink.take(), NONE);
}

#[test]
fn a_device_revoke_says_revoked_for_each_credential_it_minted() {
    let (_dir, d, sink) = setup();
    let device = pair(&d, None);
    mint(&d, PEER, "laptop", Some(&device));
    mint(&d, OTHER, "desk", Some(&device));
    mint(&d, "dddddddd-4444-4444-4444-444444444444", "host", None);
    sink.take();
    d.revoke(&device, T0).unwrap();
    let mut got = sink.take();
    got.sort_by_key(|v| v["daemonId"].to_string());
    assert_eq!(
        got,
        [
            event(PEER, "laptop", "revoked"),
            event(OTHER, "desk", "revoked")
        ]
    );
    d.revoke(&device, T0).unwrap();
    d.close_expired_peers(T0).unwrap();
    assert_eq!(sink.take(), NONE);
}

#[test]
fn the_expiry_sweep_says_revoked_once() {
    let (_dir, d, sink) = setup();
    let device = pair(&d, Some(10));
    mint(&d, PEER, "laptop", Some(&device));
    sink.take();
    d.close_expired_peers(T0 + 9_999).unwrap();
    assert_eq!(sink.take(), NONE);
    d.close_expired_peers(T0 + 10_000).unwrap();
    assert_eq!(sink.take(), [event(PEER, "laptop", "revoked")]);
    d.close_expired_peers(T0 + 20_000).unwrap();
    d.revoke(&device, T0 + 20_000).unwrap();
    d.revoke_peer(PEER, None, T0 + 20_000).unwrap();
    assert_eq!(sink.take(), NONE);
}

#[test]
fn a_failed_emit_does_not_fail_the_command() {
    let (_dir, db) = fresh_db();
    let d = Devices::new(Arc::new(db));
    let sink = Arc::new(Recorder {
        fail: true,
        ..Recorder::default()
    });
    d.set_event_sink(sink.clone());
    mint(&d, PEER, "laptop", None);
    d.set_peer_rooms(PEER, true, T0).unwrap();
    d.revoke_peer(PEER, None, T0).unwrap();
    assert_eq!(sink.take().len(), 3);
}
