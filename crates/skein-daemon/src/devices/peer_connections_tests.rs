use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::db::test_support::fresh_db;

const T0: i64 = 1_000_000;
const OWN: &str = "11111111-1111-1111-1111-111111111111";
const PEER: &str = "22222222-2222-2222-2222-222222222222";
const OTHER: &str = "33333333-3333-3333-3333-333333333333";

fn setup() -> (tempfile::TempDir, Devices) {
    let (dir, db) = fresh_db();
    (dir, Devices::new(Arc::new(db)))
}

fn mint(d: &Devices, peer: &str, device: Option<&str>) -> MintedPeer {
    d.mint_peer(OWN, peer, "host", device, T0).unwrap()
}

fn pair(d: &Devices, expires_in_secs: Option<u64>) -> String {
    let o = d.open_pairing(None, expires_in_secs, T0).unwrap();
    d.redeem(o.code.expose(), None, T0).unwrap().device_id
}

async fn reason(g: &PeerConnectionGuard) -> Option<CloseReason> {
    tokio::time::timeout(Duration::from_millis(50), g.closed())
        .await
        .ok()
}

fn refused(r: &Result<PeerConnectionGuard, RegisterRefusal>) -> bool {
    matches!(r, Err(RegisterRefusal::Revoked))
}

#[tokio::test]
async fn newer_connection_replaces_and_old_drop_keeps_the_newer() {
    let (_dir, d) = setup();
    let m = mint(&d, PEER, None);
    let first = d.register_peer_connection(&m.credential_id).unwrap();
    assert!(!d.is_peer_connected(&m.credential_id));
    assert!(first.activate());
    assert!(d.is_peer_connected(&m.credential_id));
    let second = d.register_peer_connection(&m.credential_id).unwrap();
    assert_eq!(reason(&first).await, None);
    assert!(second.activate());
    assert_eq!(reason(&first).await, Some(CloseReason::Replaced));
    assert!(!first.activate());
    assert_eq!(reason(&second).await, None);
    drop(first);
    assert!(d.is_peer_connected(&m.credential_id));
    // The newer one is still the registered one: a revoke reaches it.
    d.revoke_peer(PEER, None, T0 + 1).unwrap();
    assert_eq!(reason(&second).await, Some(CloseReason::Revoked));
    drop(second);
    assert!(!d.is_peer_connected(&m.credential_id));
}

#[tokio::test]
async fn revoke_and_remint_close_only_that_peer_and_refuse_registration() {
    let (_dir, d) = setup();
    let a = mint(&d, PEER, None);
    let b = mint(&d, OTHER, None);
    let ga = d.register_peer_connection(&a.credential_id).unwrap();
    let gb = d.register_peer_connection(&b.credential_id).unwrap();
    let a2 = mint(&d, PEER, None);
    assert_eq!(reason(&ga).await, Some(CloseReason::Revoked));
    assert_eq!(reason(&gb).await, None);
    assert!(refused(&d.register_peer_connection(&a.credential_id)));
    d.revoke_peer(PEER, Some(&a2.credential_id), T0 + 1)
        .unwrap();
    assert!(refused(&d.register_peer_connection(&a2.credential_id)));
    assert_eq!(reason(&gb).await, None);
}

#[tokio::test]
async fn device_revoke_fires_the_credentials_connection() {
    let (_dir, d) = setup();
    let device = pair(&d, None);
    let m = mint(&d, PEER, Some(&device));
    let kept = mint(&d, OTHER, None);
    let g = d.register_peer_connection(&m.credential_id).unwrap();
    let k = d.register_peer_connection(&kept.credential_id).unwrap();
    d.clone().revoke(&device, T0 + 1).unwrap();
    assert_eq!(reason(&g).await, Some(CloseReason::Revoked));
    assert_eq!(reason(&k).await, None);
    assert!(refused(&d.register_peer_connection(&m.credential_id)));
}

#[tokio::test]
async fn expiry_sweep_revokes_and_fires() {
    let (_dir, d) = setup();
    let device = pair(&d, Some(10));
    let m = mint(&d, PEER, Some(&device));
    let kept = mint(&d, OTHER, None);
    let g = d.register_peer_connection(&m.credential_id).unwrap();
    let k = d.register_peer_connection(&kept.credential_id).unwrap();
    assert_eq!(d.close_expired_peers(T0 + 9_999).unwrap(), 0);
    assert_eq!(d.close_expired_peers(T0 + 10_000).unwrap(), 1);
    assert_eq!(reason(&g).await, Some(CloseReason::Expired));
    assert_eq!(reason(&k).await, None);
    assert!(refused(&d.register_peer_connection(&m.credential_id)));
    assert_eq!(d.close_expired_peers(T0 + 10_001).unwrap(), 0);
    assert_eq!(
        d.authenticate(m.token.expose(), T0 + 10_001).unwrap(),
        TokenCheck::Revoked
    );
}

#[tokio::test]
async fn pending_is_capped_and_a_dropped_one_leaves_the_active_one() {
    let (_dir, d) = setup();
    let m = mint(&d, PEER, None);
    let active = d.register_peer_connection(&m.credential_id).unwrap();
    assert!(active.activate());
    let mut pending: Vec<_> = (0..peer_connections::MAX_PENDING_PER_CREDENTIAL)
        .map(|_| d.register_peer_connection(&m.credential_id).unwrap())
        .collect();
    assert!(matches!(
        d.register_peer_connection(&m.credential_id),
        Err(RegisterRefusal::TooMany)
    ));
    pending.pop();
    let again = d.register_peer_connection(&m.credential_id).unwrap();
    drop(again);
    pending.clear();
    assert_eq!(reason(&active).await, None);
    assert!(d.is_peer_connected(&m.credential_id));
}

#[tokio::test]
async fn a_revoked_pending_connection_is_fired_and_cannot_activate() {
    let (_dir, d) = setup();
    let device = pair(&d, Some(10));
    let by_revoke = mint(&d, PEER, None);
    let by_expiry = mint(&d, OTHER, Some(&device));
    let a = d
        .register_peer_connection(&by_revoke.credential_id)
        .unwrap();
    let b = d
        .register_peer_connection(&by_expiry.credential_id)
        .unwrap();
    d.revoke_peer(PEER, None, T0 + 1).unwrap();
    assert_eq!(d.close_expired_peers(T0 + 10_000).unwrap(), 1);
    assert_eq!(reason(&a).await, Some(CloseReason::Revoked));
    assert_eq!(reason(&b).await, Some(CloseReason::Expired));
    assert!(!a.activate());
    assert!(!b.activate());
    assert!(!d.is_peer_connected(&by_revoke.credential_id));
}

#[test]
fn the_closing_check_stays_true_after_the_entry_is_gone() {
    let (_dir, d) = setup();
    let m = mint(&d, PEER, None);
    let first = d.register_peer_connection(&m.credential_id).unwrap();
    assert!(first.activate());
    let closing = first.closing_check();
    assert!(!closing());
    let second = d.register_peer_connection(&m.credential_id).unwrap();
    assert!(second.activate());
    drop(first);
    assert!(closing());
}
