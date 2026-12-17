use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::db::Database;
use crate::db::test_support::fresh_db;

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

async fn stays_open(g: &ConnectionGuard) -> bool {
    tokio::time::timeout(Duration::from_millis(50), g.closed())
        .await
        .is_err()
}

fn refusal(r: Result<ConnectionGuard, RegisterRefusal>) -> RegisterRefusal {
    r.err().expect("registration should be refused")
}

#[test]
fn register_counts_and_drop_uncounts() {
    let (_dir, _db, d) = setup();
    let p = pair(&d);
    assert_eq!(d.connection_count(&p.device_id), 0);
    let g = d.register_connection(&p.device_id, None, 5).unwrap();
    assert_eq!(d.connection_count(&p.device_id), 1);
    assert_eq!(g.reason(), None);
    drop(g);
    assert_eq!(d.connection_count(&p.device_id), 0);
}

#[tokio::test]
async fn revoke_closes_every_connection_of_that_device_only() {
    let (_dir, _db, d) = setup();
    let a = pair(&d);
    let b = pair(&d);
    let a1 = d.register_connection(&a.device_id, None, 5).unwrap();
    let a2 = d.register_connection(&a.device_id, None, 5).unwrap();
    let b1 = d.register_connection(&b.device_id, None, 5).unwrap();
    d.revoke(&a.device_id, T0 + 10).unwrap();
    assert_eq!(a1.closed().await, CloseReason::Revoked);
    assert_eq!(a2.closed().await, CloseReason::Revoked);
    assert_eq!(a1.reason(), Some(CloseReason::Revoked));
    assert!(stays_open(&b1).await);
    assert_eq!(b1.reason(), None);
}

#[test]
fn register_after_revoke_is_refused_through_any_clone() {
    let (_dir, _db, d) = setup();
    let p = pair(&d);
    let other = d.clone();
    d.revoke(&p.device_id, T0 + 10).unwrap();
    assert_eq!(
        refusal(d.register_connection(&p.device_id, None, 5)),
        RegisterRefusal::Revoked
    );
    assert_eq!(
        refusal(other.register_connection(&p.device_id, None, 5)),
        RegisterRefusal::Revoked
    );
}

#[tokio::test]
async fn revoking_twice_is_fine_and_keeps_the_reason() {
    let (_dir, _db, d) = setup();
    let p = pair(&d);
    let g = d.register_connection(&p.device_id, None, 5).unwrap();
    d.revoke(&p.device_id, T0 + 10).unwrap();
    d.revoke(&p.device_id, T0 + 20).unwrap();
    assert_eq!(g.reason(), Some(CloseReason::Revoked));
    assert_eq!(g.closed().await, CloseReason::Revoked);
}

#[test]
fn revoking_an_unknown_id_sets_no_marker() {
    let (_dir, _db, d) = setup();
    assert_eq!(d.revoke("missing", T0).unwrap_err(), "unknown_device");
    assert!(d.register_connection("missing", None, 5).is_ok());
}

#[test]
fn the_cap_is_per_device_and_frees_on_drop() {
    let (_dir, _db, d) = setup();
    let a = pair(&d);
    let b = pair(&d);
    let g1 = d.register_connection(&a.device_id, None, 2).unwrap();
    let _g2 = d.register_connection(&a.device_id, None, 2).unwrap();
    assert_eq!(
        refusal(d.register_connection(&a.device_id, None, 2)),
        RegisterRefusal::TooMany
    );
    // Another device has its own cap.
    let _b1 = d.register_connection(&b.device_id, None, 2).unwrap();
    let _b2 = d.register_connection(&b.device_id, None, 2).unwrap();
    assert_eq!(
        refusal(d.register_connection(&b.device_id, None, 2)),
        RegisterRefusal::TooMany
    );
    drop(g1);
    assert!(d.register_connection(&a.device_id, None, 2).is_ok());
}

#[tokio::test]
async fn close_expired_fires_only_the_expired_and_only_once() {
    let (_dir, _db, d) = setup();
    let p = pair(&d);
    let at = d
        .register_connection(&p.device_id, Some(T0 + 100), 9)
        .unwrap();
    let before = d
        .register_connection(&p.device_id, Some(T0 + 50), 9)
        .unwrap();
    let later = d
        .register_connection(&p.device_id, Some(T0 + 500), 9)
        .unwrap();
    let never = d.register_connection(&p.device_id, None, 9).unwrap();

    assert_eq!(d.close_expired(T0 + 49), 0);
    assert_eq!(d.close_expired(T0 + 100), 2);
    assert_eq!(d.close_expired(T0 + 100), 0);

    // Already fired: resolves at once.
    let r = tokio::time::timeout(Duration::from_millis(50), at.closed()).await;
    assert_eq!(r, Ok(CloseReason::Expired));
    assert_eq!(before.reason(), Some(CloseReason::Expired));
    assert!(stays_open(&later).await);
    assert!(stays_open(&never).await);

    // Far in the future: the later one fires, `None` never does.
    assert_eq!(d.close_expired(i64::MAX), 1);
    assert_eq!(later.reason(), Some(CloseReason::Expired));
    assert_eq!(never.reason(), None);
}

#[test]
fn expired_then_revoked_keeps_the_first_reason() {
    let (_dir, _db, d) = setup();
    let p = pair(&d);
    let g = d.register_connection(&p.device_id, Some(T0), 5).unwrap();
    assert_eq!(d.close_expired(T0), 1);
    d.revoke(&p.device_id, T0 + 1).unwrap();
    assert_eq!(g.reason(), Some(CloseReason::Expired));
}

#[test]
fn authenticate_returns_the_rows_expiry() {
    let (_dir, _db, d) = setup();
    let o = d.open_pairing(None, Some(60), T0).unwrap();
    let with = d.redeem(o.code.expose(), None, T0).unwrap();
    assert_eq!(
        d.authenticate(with.token.expose(), T0 + 1).unwrap(),
        TokenCheck::Active {
            device_id: with.device_id.clone(),
            expires_ms: Some(T0 + 60_000),
        }
    );
    let without = pair(&d);
    assert_eq!(
        d.authenticate(without.token.expose(), T0 + 2).unwrap(),
        TokenCheck::Active {
            device_id: without.device_id.clone(),
            expires_ms: None,
        }
    );
}
