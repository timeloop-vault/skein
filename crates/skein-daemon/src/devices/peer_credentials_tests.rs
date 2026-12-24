use std::sync::Arc;

use super::secrets::sha256_hex;
use super::*;
use crate::db::test_support::fresh_db;
use crate::db::{Database, PeerStatus};

const T0: i64 = 1_000_000;
const OWN: &str = "aaaaaaaa-1111-1111-1111-111111111111";
const PEER: &str = "bbbbbbbb-2222-2222-2222-222222222222";
const OTHER: &str = "cccccccc-3333-3333-3333-333333333333";

fn setup() -> (tempfile::TempDir, Arc<Database>, Devices) {
    let (dir, db) = fresh_db();
    let db = Arc::new(db);
    let devices = Devices::new(db.clone());
    (dir, db, devices)
}

fn mint(d: &Devices, peer: &str, device: Option<&str>) -> MintedPeer {
    d.mint_peer(OWN, peer, "host", device, T0).unwrap()
}

fn pair(d: &Devices, expires_in_secs: Option<u64>) -> PairedDevice {
    let o = d.open_pairing(None, expires_in_secs, T0).unwrap();
    d.redeem(o.code.expose(), None, T0).unwrap()
}

fn stored(db: &Database, token: &str) -> crate::db::PeerCredentialRow {
    db.find_peer_credential_by_token_hash(&sha256_hex(token))
        .unwrap()
        .unwrap()
}

fn check(d: &Devices, m: &MintedPeer, now_ms: i64) -> TokenCheck {
    d.authenticate(m.token.expose(), now_ms).unwrap()
}

#[test]
fn mint_stores_only_the_hash_and_debug_hides_secrets() {
    let (_dir, db, d) = setup();
    let m = mint(&d, PEER, None);
    let token = m.token.expose();
    assert_eq!(token.len(), 43);
    let row = stored(&db, token);
    assert_eq!(row.id, m.credential_id);
    assert_eq!(row.peer_daemon_id, PEER);
    assert!(!row.rooms_allowed);
    for field in [&row.id, &row.name, &row.token_hash, &row.peer_daemon_id] {
        assert!(!field.contains(token));
    }
    for shown in [
        format!("{m:?}"),
        format!("{:?}", m.token),
        format!("{row:?}"),
    ] {
        assert!(!shown.contains(token), "{shown}");
        assert!(!shown.contains(&row.token_hash), "{shown}");
    }
}

#[test]
fn peer_and_device_tokens_stay_in_their_own_tables() {
    let (_dir, db, d) = setup();
    let device = pair(&d, None);
    let m = mint(&d, PEER, Some(&device.device_id));
    assert!(
        db.find_device_by_token_hash(&sha256_hex(m.token.expose()))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        check(&d, &m, T0 + 5),
        TokenCheck::ActivePeer {
            credential_id: m.credential_id.clone(),
            peer_daemon_id: PEER.into(),
        }
    );
    assert_eq!(stored(&db, m.token.expose()).last_used_ms, Some(T0 + 5));
    assert!(matches!(
        d.authenticate(device.token.expose(), T0 + 5).unwrap(),
        TokenCheck::Active { .. }
    ));
    assert_eq!(d.authenticate("nope", T0).unwrap(), TokenCheck::Unknown);
}

#[test]
fn ids_are_checked_and_canonical() {
    let (_dir, db, d) = setup();
    let err = |own: &str, peer: &str| d.mint_peer(own, peer, "n", None, T0).unwrap_err();
    assert_eq!(err(OWN, "../x"), "invalid_id");
    assert_eq!(err(OWN, ""), "invalid_id");
    assert_eq!(err(OWN, OWN), "self_link");
    assert_eq!(err(OWN, &OWN.to_uppercase()), "self_link");
    assert_eq!(err(&OWN.to_uppercase(), &OWN.replace('-', "")), "self_link");
    assert_eq!(d.list_peers(T0).unwrap().len(), 0);
    let m = mint(&d, &PEER.to_uppercase(), None);
    assert_eq!(stored(&db, m.token.expose()).peer_daemon_id, PEER);
    d.set_peer_rooms(&PEER.to_uppercase(), true, T0).unwrap();
    d.revoke_peer(&PEER.replace('-', ""), None, T0).unwrap();
    assert_eq!(d.set_peer_rooms("x", true, T0).unwrap_err(), "invalid_id");
    assert_eq!(d.revoke_peer("x", None, T0).unwrap_err(), "invalid_id");
    assert_eq!(
        d.set_peer_rooms(OTHER, true, T0).unwrap_err(),
        "unknown_daemon"
    );
    assert_eq!(
        d.revoke_peer(OTHER, None, T0).unwrap_err(),
        "unknown_daemon"
    );
}

#[test]
fn rooms_starts_off_also_after_a_remint_and_changed_ms_moves_on_change() {
    let (_dir, db, d) = setup();
    let a = mint(&d, PEER, None);
    d.set_peer_rooms(PEER, false, T0 + 1).unwrap();
    assert_eq!(stored(&db, a.token.expose()).changed_ms, T0);
    d.set_peer_rooms(PEER, true, T0 + 2).unwrap();
    d.set_peer_rooms(PEER, true, T0 + 3).unwrap();
    let row = stored(&db, a.token.expose());
    assert!(row.rooms_allowed);
    assert_eq!(row.changed_ms, T0 + 2);

    let other = mint(&d, OTHER, None);
    let b = mint(&d, PEER, None);
    assert_eq!(check(&d, &a, T0 + 4), TokenCheck::Revoked);
    assert!(matches!(
        check(&d, &other, T0 + 4),
        TokenCheck::ActivePeer { .. }
    ));
    let listed = d.list_peers(T0 + 4).unwrap();
    // The reminted one's old row stays, after the active ones.
    let ids: Vec<_> = listed.iter().map(|(r, s)| (r.id.as_str(), *s)).collect();
    assert_eq!(
        ids,
        [
            (other.credential_id.as_str(), PeerStatus::Active),
            (b.credential_id.as_str(), PeerStatus::Active),
            (a.credential_id.as_str(), PeerStatus::Revoked),
        ]
    );
    assert!(!listed[1].0.rooms_allowed);
}

#[test]
fn list_keeps_revoked_rows_after_active_ones_each_oldest_first() {
    let (_dir, _db, d) = setup();
    let third = "dddddddd-4444-4444-4444-444444444444";
    let at = |peer: &str, t: i64| d.mint_peer(OWN, peer, "n", None, t).unwrap();
    let a = at(PEER, T0);
    let b = at(OTHER, T0 + 1);
    let c = at(third, T0 + 2);
    d.revoke_peer(third, None, T0 + 3).unwrap();
    d.revoke_peer(PEER, None, T0 + 4).unwrap();
    let listed = d.list_peers(T0 + 5).unwrap();
    let ids: Vec<_> = listed.iter().map(|(r, _)| r.id.clone()).collect();
    assert_eq!(ids, [b.credential_id, a.credential_id, c.credential_id]);
}

#[test]
fn revoke_is_scoped_to_the_peer_and_idempotent() {
    let (_dir, db, d) = setup();
    let a = mint(&d, PEER, None);
    let b = mint(&d, OTHER, None);
    assert_eq!(
        d.revoke_peer(PEER, Some(&b.credential_id), T0 + 1)
            .unwrap_err(),
        "unknown_daemon"
    );
    assert_eq!(stored(&db, b.token.expose()).revoked_ms, None);
    assert_eq!(stored(&db, a.token.expose()).revoked_ms, None);
    d.revoke_peer(PEER, Some(&a.credential_id), T0 + 2).unwrap();
    d.revoke_peer(PEER, Some(&a.credential_id), T0 + 3).unwrap();
    d.revoke_peer(PEER, None, T0 + 4).unwrap();
    assert_eq!(stored(&db, a.token.expose()).revoked_ms, Some(T0 + 2));
    assert_eq!(stored(&db, b.token.expose()).revoked_ms, None);

    // A late revoke naming the old credential leaves a newer one alone.
    let a2 = mint(&d, PEER, None);
    d.revoke_peer(PEER, Some(&a.credential_id), T0 + 5).unwrap();
    assert_eq!(stored(&db, a2.token.expose()).revoked_ms, None);
}

#[test]
fn an_inactive_minting_device_refuses_with_no_sweep() {
    let (dir, db, d) = setup();
    let expiring = pair(&d, Some(10));
    let m = mint(&d, PEER, Some(&expiring.device_id));
    assert_eq!(check(&d, &m, T0 + 10_000), TokenCheck::Expired);
    let status = |now| {
        let listed = d.list_peers(now).unwrap();
        assert_eq!(listed.len(), 1);
        listed[0].1
    };
    assert_eq!(status(T0 + 10_000), PeerStatus::Expired);
    assert_eq!(status(T0 + 9_999), PeerStatus::Active);
    assert_eq!(stored(&db, m.token.expose()).last_used_ms, None);

    // Revoked behind the cascade's back, then gone altogether.
    let sql = |q: &str| {
        let conn = rusqlite::Connection::open(dir.path().join("test.db")).unwrap();
        conn.execute(q, []).unwrap();
    };
    sql("UPDATE devices SET revoked_ms = 1");
    assert_eq!(check(&d, &m, T0 + 1), TokenCheck::Revoked);
    assert_eq!(status(T0 + 1), PeerStatus::Revoked);
    sql("DELETE FROM devices");
    assert_eq!(check(&d, &m, T0 + 1), TokenCheck::Revoked);
    assert_eq!(status(T0 + 1), PeerStatus::Revoked);
    assert_eq!(
        d.set_peer_rooms(PEER, true, T0 + 1).unwrap_err(),
        "unknown_daemon"
    );
    let swept = db.revoke_orphaned_peer_credentials(T0 + 1).unwrap();
    assert_eq!(swept.len(), 1);
    assert_eq!(swept[0].id, m.credential_id);
    // Swept: an expiry reads as revoked from here on.
    assert_eq!(status(T0 + 1), PeerStatus::Revoked);
}

#[test]
fn device_revoke_cascades_in_the_db() {
    let (_dir, db, d) = setup();
    let device = pair(&d, None);
    let m = mint(&d, PEER, Some(&device.device_id));
    let kept = mint(&d, OTHER, None);
    d.revoke(&device.device_id, T0 + 1).unwrap();
    d.revoke(&device.device_id, T0 + 2).unwrap();
    assert_eq!(stored(&db, m.token.expose()).revoked_ms, Some(T0 + 1));
    assert_eq!(stored(&db, kept.token.expose()).revoked_ms, None);
    assert_eq!(check(&d, &m, T0 + 3), TokenCheck::Revoked);
}

#[test]
fn an_inactive_device_cannot_mint_and_nothing_is_written() {
    let (_dir, db, d) = setup();
    let earlier = mint(&d, PEER, None);
    let revoked = pair(&d, None);
    d.revoke(&revoked.device_id, T0).unwrap();
    let expired = pair(&d, Some(10));
    for (device, now) in [
        (revoked.device_id.as_str(), T0 + 1),
        (expired.device_id.as_str(), T0 + 10_000),
        ("no-such-device", T0 + 1),
    ] {
        let err = d.mint_peer(OWN, PEER, "n", Some(device), now).unwrap_err();
        assert_eq!(err, "unknown_device");
    }
    assert_eq!(stored(&db, earlier.token.expose()).revoked_ms, None);
    let listed = d.list_peers(T0 + 1).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].0.id, earlier.credential_id);
    assert_eq!(listed[0].1, PeerStatus::Active);
}

#[test]
fn names_are_cleaned_not_refused() {
    let (_dir, db, d) = setup();
    let name = |raw: &str| {
        let m = d.mint_peer(OWN, PEER, raw, None, T0).unwrap();
        stored(&db, m.token.expose()).name
    };
    assert_eq!(name("  work\nlap\r\ntop\u{2028}x "), "work lap  top x");
    assert_eq!(name("a\u{202E}b\u{200B}c\u{7}d"), "abcd");
    assert_eq!(name(&"é".repeat(100)), "é".repeat(64));
    assert_eq!(name(""), "daemon");
    assert_eq!(name(" \n\u{FEFF}\u{1b} "), "daemon");
    assert_eq!(clean_label("abc def", 4), Some("abc".into()));
    assert_eq!(clean_label("\u{200F}", 4), None);
}

/// Make `event` on `peer_credentials` fail, over a second connection.
fn abort_on(dir: &tempfile::TempDir, event: &str) {
    let conn = rusqlite::Connection::open(dir.path().join("test.db")).unwrap();
    conn.execute_batch(&format!(
        "CREATE TRIGGER fail_peer BEFORE {event} ON peer_credentials \
         BEGIN SELECT RAISE(ABORT, 'no'); END;"
    ))
    .unwrap();
}

#[test]
fn a_device_revoke_that_cannot_revoke_credentials_changes_nothing() {
    let (dir, db, d) = setup();
    let device = pair(&d, None);
    let m = mint(&d, PEER, Some(&device.device_id));
    let g = d.register_peer_connection(&m.credential_id).unwrap();
    abort_on(&dir, "UPDATE");
    assert!(d.revoke(&device.device_id, T0 + 1).is_err());
    let row = db.find_device(&device.device_id).unwrap().unwrap();
    assert_eq!(row.revoked_ms, None);
    assert_eq!(g.reason(), None);
}

#[test]
fn a_failed_mint_keeps_the_earlier_credential_and_its_connection() {
    let (dir, db, d) = setup();
    let m = mint(&d, PEER, None);
    let g = d.register_peer_connection(&m.credential_id).unwrap();
    assert!(g.activate());
    abort_on(&dir, "INSERT");
    assert!(d.mint_peer(OWN, PEER, "host", None, T0 + 1).is_err());
    assert_eq!(stored(&db, m.token.expose()).revoked_ms, None);
    assert_eq!(g.reason(), None);
    assert!(d.is_peer_connected(&m.credential_id));
}
