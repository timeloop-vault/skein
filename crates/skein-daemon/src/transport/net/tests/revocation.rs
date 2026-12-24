//! Live connections and the device state (#979): revoke and expiry close
//! them with 1008, the real connection count, and the per-device cap.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use skein_proto::request::{DevicesRequest, FsRequest};
use skein_proto::{Reply, Request};
use tokio_tungstenite::tungstenite::Message;

use super::super::NetLimits;
use super::support::{Net, RemoteLink, refusal_of, start, start_with_devices};
use super::support_http::eventually;
use super::support_ws::{FrameWs, Ws, request_bytes, try_ws};
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn read(path: &str) -> Request {
    Request::Fs(FsRequest::ReadFileText { path: path.into() })
}

fn fast_sweep() -> NetLimits {
    NetLimits {
        expiry_sweep_interval: Duration::from_millis(50),
        // A refused connect must never lock the address out of the next one.
        rate_base_delay: Duration::ZERO,
        rate_max_delay: Duration::ZERO,
        ..NetLimits::default()
    }
}

fn now() -> i64 {
    crate::review::now_ms()
}

/// Reads until the Close message and returns its code and reason; fails when
/// none arrives within `span`.
pub(super) async fn close_of(ws: &mut Ws, span: Duration) -> (u16, String) {
    tokio::time::timeout(span, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(Some(frame)))) => {
                    return (u16::from(frame.code), frame.reason.to_string());
                }
                Some(Ok(Message::Close(None))) => panic!("a Close with no code"),
                Some(Ok(_)) => {}
                Some(Err(e)) => panic!("the connection failed before a Close: {e}"),
                None => panic!("the connection ended before a Close"),
            }
        }
    })
    .await
    .expect("no Close message in time")
}

/// A device whose token expires `secs` from now.
fn pair_expiring(net: &Net, secs: u64) -> (String, String) {
    let opened = net.devices.open_pairing(None, Some(secs), now()).unwrap();
    let paired = net
        .devices
        .redeem(opened.code.expose(), None, now())
        .unwrap();
    (paired.device_id, paired.token.expose().to_owned())
}

async fn round_trips(c: &mut FrameWs, channel: u32) {
    c.send(request_bytes(channel, &read("p"))).await;
    let (got, response) = c.response().await;
    assert_eq!(got, channel);
    assert!(response.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_devices_connection_is_closed_1008_revoked_and_its_token_is_refused() {
    let net = start(link(), fast_sweep()).await;
    let (id, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    net.devices.revoke(&id, now()).unwrap();
    let (code, reason) = close_of(&mut c.ws, Duration::from_secs(10)).await;
    assert_eq!((code, reason.as_str()), (1008, "revoked"));
    let err = try_ws(&net, &token).await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    eventually("the count drops", || net.devices.connection_count(&id) == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_device_closes_all_its_connections_and_leaves_another_device_alone() {
    let net = start(link(), fast_sweep()).await;
    let (id, token) = net.pair();
    let (other_id, other_token) = net.pair();
    let mut a1 = FrameWs::hello(&net, &token).await;
    let mut a2 = FrameWs::hello(&net, &token).await;
    let mut b = FrameWs::hello(&net, &other_token).await;
    assert_eq!(net.devices.connection_count(&id), 2);
    net.devices.revoke(&id, now()).unwrap();
    for c in [&mut a1, &mut a2] {
        let (code, reason) = close_of(&mut c.ws, Duration::from_secs(10)).await;
        assert_eq!((code, reason.as_str()), (1008, "revoked"));
    }
    round_trips(&mut b, 7).await;
    assert_eq!(net.devices.connection_count(&other_id), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_revoked_over_the_wire_by_its_own_connection_is_closed() {
    let dir = tempfile::TempDir::new().unwrap();
    let dispatcher = crate::dispatch::test_support::test_dispatcher(dir.path());
    let shared = dispatcher.devices.clone();
    let handler = Arc::new(InProcessLink::new(dispatcher));
    let net = start_with_devices(handler, link(), fast_sweep(), Some(shared)).await;
    let (id, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    let revoke = Request::Devices(DevicesRequest::Revoke {
        device_id: id.clone(),
    });
    c.send(request_bytes(1, &revoke)).await;
    // The reply may or may not beat the Close; only the Close is asserted.
    let (code, reason) = close_of(&mut c.ws, Duration::from_secs(5)).await;
    assert_eq!((code, reason.as_str()), (1008, "revoked"));
    let row = net
        .devices
        .list()
        .unwrap()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap();
    assert!(row.revoked_ms.is_some());
    let err = try_ws(&net, &token).await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expiring_token_closes_its_connection_1008_expired_and_is_then_refused() {
    let net = start(link(), fast_sweep()).await;
    let (id, token) = pair_expiring(&net, 1);
    let mut c = FrameWs::hello(&net, &token).await;
    let (code, reason) = close_of(&mut c.ws, Duration::from_secs(8)).await;
    assert_eq!((code, reason.as_str()), (1008, "expired"));
    let err = try_ws(&net, &token).await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    eventually("the count drops", || net.devices.connection_count(&id) == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_with_no_expiry_survives_many_sweeps() {
    let net = start(link(), fast_sweep()).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    // Eight sweep intervals and more.
    c.read_for(Duration::from_millis(500)).await;
    round_trips(&mut c, 3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_connection_count_is_real_one_while_connected_and_zero_after_the_close() {
    let net = start(link(), fast_sweep()).await;
    let (id, token) = net.pair();
    assert_eq!(net.devices.connection_count(&id), 0);
    let mut c = FrameWs::hello(&net, &token).await;
    assert_eq!(net.devices.connection_count(&id), 1);
    c.ws.close(None).await.unwrap();
    drop(c);
    eventually("the count returns to 0", || {
        net.devices.connection_count(&id) == 0
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_per_device_cap_refuses_a_third_connection_with_429_and_frees_a_slot_on_close() {
    let limits = NetLimits {
        max_connections_per_device: 2,
        // A real lockout, so a cap refusal that counted as a failure shows.
        rate_base_delay: Duration::from_secs(30),
        rate_max_delay: Duration::from_secs(60),
        ..fast_sweep()
    };
    let net = start(link(), limits).await;
    let (id, token) = net.pair();
    let (_, other) = net.pair();
    let first = FrameWs::hello(&net, &token).await;
    let _second = FrameWs::hello(&net, &token).await;
    let err = try_ws(&net, &token).await.expect_err("over the cap");
    assert_eq!(refusal_of(&err), (429, None, 0));
    assert_eq!(net.devices.connection_count(&id), 2);
    // The cap is not a failure: another device connects at once, and so does
    // this one with the same address once a slot is free.
    let mut ok = FrameWs::hello(&net, &other).await;
    round_trips(&mut ok, 1).await;
    drop(first);
    eventually("a slot frees", || net.devices.connection_count(&id) == 1).await;
    let mut again = FrameWs::hello(&net, &token).await;
    round_trips(&mut again, 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cap_refusal_does_not_reset_the_failure_count() {
    // Base delay 1 s. Hold the device's one slot, fail once (1 s lockout), and
    // poll the good token until the answer is the cap's 429 (no Retry-After;
    // a lockout 429 has one). A cap refusal is not a success, so the count must
    // survive: the next bad token is the SECOND failure (2 s), not the first.
    let limits = NetLimits {
        max_connections_per_device: 1,
        rate_base_delay: Duration::from_secs(1),
        rate_max_delay: Duration::from_secs(60),
        ..fast_sweep()
    };
    let net = start(link(), limits).await;
    let (_, token) = net.pair();
    let _held = FrameWs::hello(&net, &token).await;
    let err = try_ws(&net, "not-a-token").await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    let began = std::time::Instant::now();
    loop {
        assert!(began.elapsed() < Duration::from_secs(60), "no cap refusal");
        let err = try_ws(&net, &token).await.expect_err("over the cap");
        let (status, retry_after, _) = refusal_of(&err);
        assert_eq!(status, 429);
        if retry_after.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let err = try_ws(&net, "not-a-token").await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    let after_second = std::time::Instant::now();
    let err = try_ws(&net, &token).await.expect_err("locked out");
    let retry = refusal_of(&err).1.expect("a lockout has Retry-After");
    // Doubled lockout: 2 s less the time since, so a count that was reset
    // (1 s) reads 1. Only elapsed time lowers the value.
    let elapsed = after_second.elapsed().as_secs_f64();
    assert!(retry <= 2, "Retry-After {retry}");
    let retry_f = f64::from(u32::try_from(retry).unwrap());
    assert!(
        retry_f + elapsed >= 1.5,
        "Retry-After {retry} after {elapsed}s"
    );
}
