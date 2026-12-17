//! Dispatcher tests for the devices group (#977).

use std::sync::Arc;

use serde_json::Value;
use skein_proto::devices::{DeviceList, PairingOpened, parse_pairing_string};
use skein_proto::request::DevicesRequest;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::{test_dispatcher, test_dispatcher_listening};
use super::{ConnectionOrigin, Dispatcher, RequestContext};
use crate::devices::{RedeemRefusal, TokenCheck};
use crate::tls_identity::TlsIdentity;

fn now() -> i64 {
    crate::review::now_ms()
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn open_req(name: Option<&str>, expires_in_secs: Option<u64>) -> Request {
    Request::Devices(DevicesRequest::OpenPairing {
        name: name.map(str::to_owned),
        expires_in_secs,
    })
}

async fn open(d: &Arc<Dispatcher>) -> PairingOpened {
    serde_json::from_value(json_of(d.dispatch(open_req(None, None), None).await)).unwrap()
}

async fn list_as(d: &Arc<Dispatcher>, origin: ConnectionOrigin) -> DeviceList {
    let ctx = RequestContext {
        client: None,
        origin,
    };
    let r = d
        .dispatch_with(ctx, Request::Devices(DevicesRequest::List), None)
        .await;
    serde_json::from_value(json_of(r)).unwrap()
}

fn code_of(p: &PairingOpened) -> String {
    parse_pairing_string(&p.pairing).unwrap().code
}

fn remote(id: &str) -> ConnectionOrigin {
    ConnectionOrigin::Remote {
        device_id: id.to_owned(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_pairing_from_local_binds_the_key_and_a_redeemable_code() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let opened = open(&d).await;
    let parsed = parse_pairing_string(&opened.pairing).unwrap();
    let key = TlsIdentity::load_or_create(data.path()).unwrap();
    assert_eq!(parsed.key_hash, opened.key_hash);
    assert_eq!(parsed.key_hash, key.spki_sha256_hex());
    assert!(opened.expires_ms > u64::try_from(now()).unwrap());
    assert!(!format!("{opened:?}").contains(&parsed.code));

    let paired = d.devices.redeem(&parsed.code, None, now()).unwrap();
    assert_eq!(
        d.devices.redeem(&parsed.code, None, now()).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
    assert_eq!(paired.device_id.len(), 36);
}

#[tokio::test(flavor = "multi_thread")]
async fn open_pairing_from_a_remote_origin_is_refused_before_anything_happens() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let ctx = RequestContext {
        client: Some(1),
        origin: remote("dev"),
    };
    let r = d.dispatch_with(ctx, open_req(None, None), None).await;
    assert_eq!(r.unwrap_err(), "local_only");
    assert!(!data.path().join("tls").exists());
    assert_eq!(
        d.devices.redeem("anything", None, now()).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn open_pairing_without_a_listener_is_refused_and_leaves_nothing() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher_listening(data.path(), false);
    let r = d.dispatch(open_req(None, None), None).await;
    assert_eq!(r.unwrap_err(), "not_listening");
    assert!(!data.path().join("tls").exists());
    assert_eq!(
        d.devices.redeem("anything", None, now()).unwrap_err(),
        RedeemRefusal::NoOpenPairing
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_origin_still_gets_local_only_without_a_listener() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher_listening(data.path(), false);
    let ctx = RequestContext {
        client: Some(1),
        origin: remote("dev"),
    };
    let r = d.dispatch_with(ctx, open_req(None, None), None).await;
    assert_eq!(r.unwrap_err(), "local_only");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_pairing_voids_the_first_code() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let first = code_of(&open(&d).await);
    let second = code_of(&open(&d).await);
    assert_ne!(first, second);
    assert_eq!(
        d.devices.redeem(&first, None, now()).unwrap_err(),
        RedeemRefusal::WrongCode
    );
    d.devices.redeem(&second, None, now()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn list_and_revoke_follow_the_origin() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let none = list_as(&d, ConnectionOrigin::Local).await;
    assert_eq!(none.devices.len(), 0);

    let code = code_of(&open(&d).await);
    let paired = d.devices.redeem(&code, Some("phone"), now()).unwrap();
    let id = paired.device_id.clone();

    let local = list_as(&d, ConnectionOrigin::Local).await;
    assert_eq!(local.devices.len(), 1);
    assert_eq!(local.devices[0].id, id);
    assert_eq!(local.devices[0].name, "phone");
    assert!(!local.devices[0].own);
    assert_eq!(local.devices[0].connections, 0);
    assert!(list_as(&d, remote(&id)).await.devices[0].own);
    assert!(!list_as(&d, remote("someone-else")).await.devices[0].own);

    // Revoke is allowed from a remote origin, and is idempotent.
    let ctx = RequestContext {
        client: None,
        origin: remote(&id),
    };
    let revoke = Request::Devices(DevicesRequest::Revoke {
        device_id: id.clone(),
    });
    d.dispatch_with(ctx, revoke, None).await.unwrap();
    assert_eq!(
        d.devices
            .authenticate(paired.token.expose(), now())
            .unwrap(),
        TokenCheck::Revoked
    );
    let after = list_as(&d, ConnectionOrigin::Local).await;
    assert!(after.devices[0].revoked_ms.is_some());

    let unknown = d
        .dispatch(
            Request::Devices(DevicesRequest::Revoke {
                device_id: "nope".into(),
            }),
            None,
        )
        .await;
    assert_eq!(unknown.unwrap_err(), "unknown_device");
}

#[tokio::test(flavor = "multi_thread")]
async fn list_reports_the_live_connection_count() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let busy = d
        .devices
        .redeem(&code_of(&open(&d).await), Some("busy"), now())
        .unwrap();
    let idle = d
        .devices
        .redeem(&code_of(&open(&d).await), Some("idle"), now())
        .unwrap();
    let _g1 = d
        .devices
        .register_connection(&busy.device_id, None, 5)
        .unwrap();
    let g2 = d
        .devices
        .register_connection(&busy.device_id, None, 5)
        .unwrap();

    let count =
        |l: &DeviceList, id: &str| l.devices.iter().find(|e| e.id == id).unwrap().connections;
    let list = list_as(&d, ConnectionOrigin::Local).await;
    assert_eq!(count(&list, &busy.device_id), 2);
    assert_eq!(count(&list, &idle.device_id), 0);

    drop(g2);
    let list = list_as(&d, ConnectionOrigin::Local).await;
    assert_eq!(count(&list, &busy.device_id), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_survives_a_restart() {
    let data = TempDir::new().unwrap();
    let first = {
        let d = test_dispatcher(data.path());
        open(&d).await.key_hash
    };
    let d = test_dispatcher(data.path());
    assert_eq!(open(&d).await.key_hash, first);
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_name_and_expiry_are_refused() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let bad_name = d.dispatch(open_req(Some("   "), None), None).await;
    assert_eq!(bad_name.unwrap_err(), "invalid_name");
    let bad_expiry = d.dispatch(open_req(None, Some(0)), None).await;
    assert_eq!(bad_expiry.unwrap_err(), "invalid_expiry");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invalid_request_creates_no_key() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let ctx = || RequestContext::local(None);
    let r = d
        .dispatch_with(ctx(), open_req(Some("   "), None), None)
        .await;
    assert_eq!(r.unwrap_err(), "invalid_name");
    let r = d.dispatch_with(ctx(), open_req(None, Some(0)), None).await;
    assert_eq!(r.unwrap_err(), "invalid_expiry");
    assert!(!data.path().join("tls").exists());
}

#[test]
fn a_remote_context_carries_its_device_id() {
    let ctx = RequestContext::remote(None, "dev-1".to_owned());
    assert_eq!(ctx.origin, remote("dev-1"));
    assert_eq!(ctx.client, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_open_does_not_void_an_open_pairing() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let code = code_of(&open(&d).await);
    d.dispatch(open_req(Some("   "), None), None)
        .await
        .unwrap_err();
    d.devices.redeem(&code, None, now()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tls_failure_does_not_void_an_open_pairing() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let code = code_of(&open(&d).await);

    std::fs::write(data.path().join("tls").join("skeind-key.pem"), b"not a key").unwrap();

    let refused = d.dispatch(open_req(None, None), None).await.unwrap_err();
    assert!(refused.starts_with("tls_identity_unavailable"), "{refused}");
    assert!(!refused.contains("-----"), "{refused}");

    d.devices.redeem(&code, None, now()).unwrap();
}

#[test]
fn a_local_context_is_local_and_yields_is_true() {
    let ctx = RequestContext::local(None);
    assert_eq!(ctx.origin, ConnectionOrigin::Local);
    assert_eq!(ctx.client, None);
    assert_eq!(
        RequestContext::local(Some(3)).origin,
        ConnectionOrigin::Local
    );
    assert!(Dispatcher::yields(&open_req(None, None)));
}
