use std::sync::Arc;

use skein_proto::wire::ClientKind;

use super::secrets::sha256_hex;
use super::*;
use crate::db::Database;
use crate::db::test_support::{break_device_writes, fresh_db};

const T0: i64 = 1_000_000;

fn setup() -> (tempfile::TempDir, Arc<Database>, Devices) {
    let (dir, db) = fresh_db();
    let db = Arc::new(db);
    let devices = Devices::new(db.clone());
    (dir, db, devices)
}

fn pair(d: &Devices) -> PairedDevice {
    let o = d.open_pairing(None, None, T0).unwrap();
    d.redeem(o.code.expose(), None, T0 + 1).unwrap()
}

#[test]
fn redeem_issues_a_token_and_stores_only_its_hash() {
    let (_dir, db, d) = setup();
    let p = pair(&d);
    let token = p.token.expose();
    assert_eq!(token.len(), 43);
    let rows = db.list_devices().unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.id, p.device_id);
    assert_eq!(row.token_hash, sha256_hex(token));
    assert_eq!(row.token_hash.len(), 64);
    assert!(!format!("{row:?}").contains(token));
    assert_eq!(row.name, "device");
    assert_eq!(row.revoked_ms, None);
}

#[test]
fn authenticate_active_records_last_used() {
    let (_dir, db, d) = setup();
    let p = pair(&d);
    let got = d.authenticate(p.token.expose(), T0 + 50).unwrap();
    assert_eq!(
        got,
        TokenCheck::Active {
            device_id: p.device_id.clone(),
            expires_ms: None,
        }
    );
    assert_eq!(db.list_devices().unwrap()[0].last_used_ms, Some(T0 + 50));
}

#[test]
fn unknown_and_malformed_tokens_are_unknown() {
    let (_dir, _db, d) = setup();
    let _ = pair(&d);
    assert_eq!(d.authenticate("", T0).unwrap(), TokenCheck::Unknown);
    assert_eq!(d.authenticate("nope", T0).unwrap(), TokenCheck::Unknown);
    let other = DeviceToken::generate().unwrap();
    assert_eq!(
        d.authenticate(other.expose(), T0).unwrap(),
        TokenCheck::Unknown
    );
}

#[test]
fn revoke_is_idempotent_and_keeps_the_first_time() {
    let (_dir, db, d) = setup();
    let p = pair(&d);
    d.revoke(&p.device_id, T0 + 10).unwrap();
    assert_eq!(
        d.authenticate(p.token.expose(), T0 + 11).unwrap(),
        TokenCheck::Revoked
    );
    d.revoke(&p.device_id, T0 + 99).unwrap();
    assert_eq!(db.list_devices().unwrap()[0].revoked_ms, Some(T0 + 10));
    assert_eq!(d.revoke("missing", T0).unwrap_err(), "unknown_device");
}

#[test]
fn token_expiry_boundary() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, Some(60), T0).unwrap();
    let p = d.redeem(o.code.expose(), None, T0).unwrap();
    let end = T0 + 60_000;
    assert!(matches!(
        d.authenticate(p.token.expose(), end - 1).unwrap(),
        TokenCheck::Active { .. }
    ));
    assert_eq!(
        d.authenticate(p.token.expose(), end).unwrap(),
        TokenCheck::Expired
    );
}

#[test]
fn no_expiry_never_expires_and_revoked_beats_expired() {
    assert!(!is_expired(None, i64::MAX));
    assert!(is_expired(Some(5), 5));
    assert!(!is_expired(Some(5), 4));
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, Some(1), T0).unwrap();
    let p = d.redeem(o.code.expose(), None, T0).unwrap();
    d.revoke(&p.device_id, T0 + 1).unwrap();
    assert_eq!(
        d.authenticate(p.token.expose(), T0 + 5000).unwrap(),
        TokenCheck::Revoked
    );
    let p2 = pair(&d);
    assert!(matches!(
        d.authenticate(p2.token.expose(), i64::MAX).unwrap(),
        TokenCheck::Active { .. }
    ));
}

#[test]
fn a_code_works_exactly_once() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    d.redeem(o.code.expose(), None, T0 + 1).unwrap();
    assert_eq!(
        d.redeem(o.code.expose(), None, T0 + 2).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
}

#[test]
fn a_new_pairing_voids_the_old_code() {
    let (_dir, _db, d) = setup();
    let old = d.open_pairing(None, None, T0).unwrap();
    let new = d.open_pairing(None, None, T0).unwrap();
    assert_eq!(
        d.redeem(old.code.expose(), None, T0 + 1).unwrap_err(),
        RedeemRefusal::WrongCode
    );
    d.redeem(new.code.expose(), None, T0 + 2).unwrap();
}

#[test]
fn a_wrong_code_does_not_consume_the_pairing() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    for _ in 0..20 {
        assert_eq!(
            d.redeem("wrong", None, T0 + 1).unwrap_err(),
            RedeemRefusal::WrongCode
        );
    }
    assert_eq!(
        d.redeem("", None, T0 + 1).unwrap_err(),
        RedeemRefusal::WrongCode
    );
    d.redeem(o.code.expose(), None, T0 + 2).unwrap();
}

#[test]
fn no_pairing_means_no_redeem() {
    let (_dir, _db, d) = setup();
    assert_eq!(
        d.redeem("x", None, T0).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
}

#[test]
fn code_life_is_five_minutes() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    assert_eq!(o.expires_ms, T0 + PAIRING_CODE_TTL_MS);
    assert_eq!(PAIRING_CODE_TTL_MS, 300_000);
    d.redeem(o.code.expose(), None, T0 + PAIRING_CODE_TTL_MS - 1)
        .unwrap();

    let o = d.open_pairing(None, None, T0).unwrap();
    assert_eq!(
        d.redeem(o.code.expose(), None, T0 + PAIRING_CODE_TTL_MS)
            .unwrap_err(),
        RedeemRefusal::Expired
    );
    // The expired pairing was cleared.
    assert_eq!(
        d.redeem(o.code.expose(), None, T0 + 1).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
    let o = d.open_pairing(None, None, T0).unwrap();
    assert_eq!(
        d.redeem(o.code.expose(), None, T0 + PAIRING_CODE_TTL_MS + 1)
            .unwrap_err(),
        RedeemRefusal::Expired
    );
}

#[test]
fn open_pairing_validates_name_and_expiry() {
    let (_dir, _db, d) = setup();
    for bad in ["", "   ", "a\nb", "tab\there", &"x".repeat(65)] {
        assert_eq!(
            d.open_pairing(Some(bad.into()), None, T0).unwrap_err(),
            "invalid_name",
            "{bad:?}"
        );
    }
    d.open_pairing(Some("x".repeat(64)), None, T0).unwrap();
    d.open_pairing(Some("  phone ".into()), None, T0).unwrap();
    for bad in [0, 10 * 365 * 24 * 60 * 60 + 1, u64::MAX] {
        assert_eq!(
            d.open_pairing(None, Some(bad), T0).unwrap_err(),
            "invalid_expiry"
        );
    }
    d.open_pairing(None, Some(10 * 365 * 24 * 60 * 60), i64::MAX)
        .unwrap();
}

#[test]
fn redeem_validates_the_client_name_without_spending_the_code() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    assert_eq!(
        d.redeem(o.code.expose(), Some("  "), T0).unwrap_err(),
        RedeemRefusal::InvalidName
    );
    d.redeem(o.code.expose(), Some(" tablet "), T0).unwrap();
}

#[test]
fn host_name_wins_over_client_name() {
    let (_dir, db, d) = setup();
    let o = d.open_pairing(Some("host-name".into()), None, T0).unwrap();
    d.redeem(o.code.expose(), Some("client-name"), T0).unwrap();
    let o = d.open_pairing(None, None, T0 + 1).unwrap();
    d.redeem(o.code.expose(), Some(" client-name "), T0 + 1)
        .unwrap();
    let rows = db.list_devices().unwrap();
    assert_eq!(rows[0].name, "host-name");
    assert_eq!(rows[1].name, "client-name");
}

#[test]
fn two_pairings_give_different_codes_and_tokens() {
    let (_dir, _db, d) = setup();
    let a = d.open_pairing(None, None, T0).unwrap();
    let ta = d.redeem(a.code.expose(), None, T0).unwrap();
    let b = d.open_pairing(None, None, T0).unwrap();
    let tb = d.redeem(b.code.expose(), None, T0).unwrap();
    assert_ne!(a.code.expose(), b.code.expose());
    assert_ne!(ta.token.expose(), tb.token.expose());
    assert_ne!(ta.device_id, tb.device_id);
}

#[test]
fn a_failed_insert_still_spends_the_pairing() {
    let (_dir, db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    break_device_writes(&db);
    let err = d.redeem(o.code.expose(), None, T0).unwrap_err();
    assert_eq!(err.as_code(), "internal");
    assert_eq!(
        d.redeem(o.code.expose(), None, T0).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
}

#[test]
fn redeem_refusal_codes() {
    assert_eq!(RedeemRefusal::NoOpenPairing.as_code(), "no_open_pairing");
    assert_eq!(RedeemRefusal::WrongCode.as_code(), "wrong_code");
    assert_eq!(RedeemRefusal::Expired.as_code(), "expired");
    assert_eq!(RedeemRefusal::InvalidName.as_code(), "invalid_name");
}

#[test]
fn list_is_oldest_first() {
    let (_dir, _db, d) = setup();
    for t in [T0 + 30, T0 + 10, T0 + 20] {
        let o = d.open_pairing(None, None, t).unwrap();
        d.redeem(o.code.expose(), None, t).unwrap();
    }
    let created: Vec<i64> = d.list().unwrap().iter().map(|r| r.created_ms).collect();
    assert_eq!(created, [T0 + 10, T0 + 20, T0 + 30]);
}

#[test]
fn debug_output_never_contains_a_secret() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    let code = o.code.expose().to_string();
    let s = format!("{o:?}");
    assert!(!s.contains(&code), "{s}");
    assert!(s.contains("<redacted>"), "{s}");
    let p = d.redeem(&code, None, T0).unwrap();
    let token = p.token.expose().to_string();
    let s = format!("{p:?} {:?} {:?}", p.token, o.code);
    assert!(!s.contains(&token), "{s}");
    assert!(!s.contains(&code), "{s}");
    assert!(s.contains("<redacted>"), "{s}");
}

#[test]
fn concurrent_redeems_of_one_code_have_exactly_one_winner() {
    use std::sync::Barrier;
    const N: usize = 16;
    let (_dir, db, d) = setup();
    let o = d.open_pairing(None, None, T0).unwrap();
    let code = o.code.expose().to_string();
    let barrier = Arc::new(Barrier::new(N));
    let handles: Vec<_> = (0..N)
        .map(|_| {
            let (d, code, barrier) = (d.clone(), code.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                d.redeem(&code, None, T0 + 1)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let wins = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(wins, 1);
    for r in results.iter().filter_map(|r| r.as_ref().err()) {
        assert_eq!(*r, RedeemRefusal::NoOpenPairing);
    }
    assert_eq!(db.list_devices().unwrap().len(), 1);
    assert_eq!(d.list().unwrap().len(), 1);
}

#[test]
fn invisible_and_bidi_characters_in_a_name_are_refused() {
    let (_dir, _db, d) = setup();
    for c in [
        '\u{061C}', '\u{200B}', '\u{200E}', '\u{202E}', '\u{2066}', '\u{FEFF}',
    ] {
        let bad = format!("pho{c}ne");
        assert_eq!(
            d.open_pairing(Some(bad.clone()), None, T0).unwrap_err(),
            "invalid_name",
            "U+{:04X}",
            u32::from(c)
        );
        let o = d.open_pairing(None, None, T0).unwrap();
        assert_eq!(
            d.redeem(o.code.expose(), Some(&bad), T0).unwrap_err(),
            RedeemRefusal::InvalidName,
            "U+{:04X}",
            u32::from(c)
        );
    }
    let name = "Stefans telefon \u{e5}\u{e4}\u{f6}";
    d.open_pairing(Some(name.into()), None, T0).unwrap();
    let o = d.open_pairing(None, None, T0).unwrap();
    d.redeem(o.code.expose(), Some(name), T0).unwrap();
    assert_eq!(d.list().unwrap()[0].name, name);
}

#[test]
fn validate_pairing_request_trims_and_converts() {
    let (name, ttl) = Devices::validate_pairing_request(Some("  phone "), Some(90)).unwrap();
    assert_eq!(name.as_deref(), Some("phone"));
    assert_eq!(ttl, Some(90_000));
    assert_eq!(
        Devices::validate_pairing_request(None, None).unwrap(),
        (None, None)
    );
    for bad in [0, MAX_EXPIRES_IN_SECS + 1] {
        assert_eq!(
            Devices::validate_pairing_request(None, Some(bad)).unwrap_err(),
            "invalid_expiry"
        );
    }
    assert!(Devices::validate_pairing_request(None, Some(MAX_EXPIRES_IN_SECS)).is_ok());
}

#[test]
fn a_device_row_debug_hides_the_hash_and_shows_the_id() {
    let row = DeviceRow {
        id: "device-id-1".into(),
        name: "phone".into(),
        token_hash: "0123456789abcdef-hash-value".into(),
        created_ms: 1,
        last_used_ms: None,
        expires_ms: None,
        revoked_ms: None,
        kind: None,
    };
    let s = format!("{row:?}");
    assert!(!s.contains(&row.token_hash), "{s}");
    assert!(s.contains(&row.id), "{s}");
}

#[test]
fn devices_survive_reopening_the_database() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("test.db");
    let token = {
        let d = Devices::new(Arc::new(Database::open(&path).unwrap()));
        pair(&d).token
    };
    let d = Devices::new(Arc::new(Database::open(&path).unwrap()));
    assert!(matches!(
        d.authenticate(token.expose(), T0 + 100).unwrap(),
        TokenCheck::Active { .. }
    ));
    assert_eq!(d.list().unwrap().len(), 1);
}

#[test]
fn the_client_kind_round_trips_and_is_written_only_when_it_changes() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("test.db");
    let db = Arc::new(Database::open(&path).unwrap());
    let d = Devices::new(Arc::clone(&db));
    let id = pair(&d).device_id;
    assert_eq!(d.list().unwrap()[0].kind, None);
    assert!(db.set_device_kind(&id, ClientKind::Cli).unwrap());
    assert!(!db.set_device_kind(&id, ClientKind::Cli).unwrap());
    assert!(db.set_device_kind(&id, ClientKind::App).unwrap());
    drop((d, db));
    let db = Database::open(&path).unwrap();
    let row = db.find_device(&id).unwrap().unwrap();
    assert_eq!(row.kind, Some(ClientKind::App));
}
