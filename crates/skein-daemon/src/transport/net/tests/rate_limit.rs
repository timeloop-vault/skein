//! The per-address failure limiter at the `/ws` upgrade (#979): a bad token
//! locks the address out, a blocked request is answered 429 before any db
//! lookup, and only a 401 counts.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use skein_proto::Reply;

use super::super::NetLimits;
use super::support::{Net, RemoteLink, refusal_of, start};
use super::support_http::{exchange, upgrade_head};
use super::support_ws::try_ws;
use crate::transport::tests::support::FakeLink;

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn limits(base: Duration) -> NetLimits {
    NetLimits {
        rate_base_delay: base,
        rate_max_delay: Duration::from_secs(60),
        ..NetLimits::default()
    }
}

/// A 401 for a bad token (and the lockout it starts).
async fn fail(net: &Net) {
    let err = try_ws(net, "not-a-token").await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
}

/// Polls `token` until it connects. Blocked polls are not failures, so they
/// do not extend the lockout. The limit only guards against hanging.
async fn until_connects(net: &Net, token: &str) {
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(60), "never connected");
        match try_ws(net, token).await {
            Ok(_) => return,
            Err(e) => assert_eq!(refusal_of(&e).0, 429),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn used(net: &Net, id: &str) -> Option<i64> {
    net.devices
        .list()
        .unwrap()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .last_used_ms
}

/// Polls with a bad token until it is answered 401 (the lockout is over and
/// this is one more consecutive failure). Same guard as `until_connects`.
async fn until_fails(net: &Net) {
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(60), "never refused");
        match try_ws(net, "not-a-token").await {
            Err(e) if refusal_of(&e).0 == 401 => return,
            Err(e) => assert_eq!(refusal_of(&e).0, 429),
            Ok(_) => panic!("a bad token connected"),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rate_limit_a_bad_token_locks_the_address_out_even_for_a_good_token() {
    // 30 s: no machine stall makes the lockout end before the next request.
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let (_, good) = net.pair();
    fail(&net).await;
    let err = try_ws(&net, &good).await.expect_err("locked out");
    let (status, retry_after, body) = refusal_of(&err);
    assert_eq!(status, 429);
    assert!(retry_after.is_some_and(|s| s >= 1), "{retry_after:?}");
    assert_eq!(body, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rate_limit_lets_the_address_in_again_once_the_delay_has_passed() {
    // No assertion here depends on when a request lands: it only polls until
    // the good token connects and checks it was not before the delay.
    let net = start(link(), limits(Duration::from_millis(1500))).await;
    let (_, good) = net.pair();
    let began = Instant::now();
    fail(&net).await;
    until_connects(&net, &good).await;
    // The lockout began after `began`, so it cannot have ended before this.
    assert!(began.elapsed() >= Duration::from_millis(1500));
}

#[tokio::test(flavor = "multi_thread")]
async fn each_consecutive_failure_locks_out_for_longer() {
    let net = start(link(), limits(Duration::from_secs(3))).await;
    let (_, good) = net.pair();
    fail(&net).await;
    // A bad token once the lockout ended is the second consecutive failure
    // (a good one would reset the count): 6 s, not 3 s.
    until_fails(&net).await;
    let after_second = Instant::now();
    let err = try_ws(&net, &good).await.expect_err("locked out");
    let retry = refusal_of(&err).1.unwrap();
    // The 6 s lockout began shortly before `after_second`, so at least 6 s
    // minus the time since remains (Retry-After rounds up). A lockout that did
    // not double would give at most 3 + 1 in total. Only elapsed time lowers
    // the value, so a slow machine cannot fail this.
    let elapsed = after_second.elapsed().as_secs_f64();
    assert!(retry <= 6, "Retry-After {retry}");
    let retry_f = f64::from(u32::try_from(retry).unwrap());
    assert!(
        retry_f + elapsed >= 5.0,
        "Retry-After {retry} after {elapsed}s"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_request_does_not_touch_the_device_store() {
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let (id, good) = net.pair();
    // One real use first, so `last_used_ms` has a value to keep.
    drop(try_ws(&net, &good).await.unwrap());
    let before = used(&net, &id);
    assert!(before.is_some());
    fail(&net).await;
    for _ in 0..3 {
        let err = try_ws(&net, &good).await.expect_err("locked out");
        assert_eq!(refusal_of(&err).0, 429);
        assert_eq!(used(&net, &id), before);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn once_the_lockout_ends_the_token_is_looked_up_again() {
    // The control for the test above; it asserts no 429 at a fixed moment.
    let net = start(link(), limits(Duration::from_millis(1500))).await;
    let (id, good) = net.pair();
    drop(try_ws(&net, &good).await.unwrap());
    let before = used(&net, &id);
    fail(&net).await;
    until_connects(&net, &good).await;
    assert!(used(&net, &id) > before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_success_resets_the_count_so_the_next_failure_gets_the_base_delay_again() {
    // Base delay 3 s. bad (3 s lockout), wait it out, good (a success: the
    // count is forgotten), bad again. With the reset that is the FIRST failure
    // again: lockout 3 s, so Retry-After is at most 3. Without it that would be
    // the second failure, 6 s, and Retry-After at least 4 for as long as under
    // two seconds have passed. Only Retry-After is asserted; passing time can
    // only lower it.
    let net = start(link(), limits(Duration::from_secs(3))).await;
    let (_, good) = net.pair();
    fail(&net).await;
    until_connects(&net, &good).await;
    fail(&net).await;
    let err = try_ws(&net, &good).await.expect_err("locked out");
    let retry = refusal_of(&err).1.unwrap();
    assert!(retry <= 3, "Retry-After {retry}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_authorization_header_counts_as_a_failure() {
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let (_, good) = net.pair();
    let answer = exchange(&net, upgrade_head("GET", "/ws", None).as_bytes()).await;
    assert_eq!(answer.status, 401);
    let err = try_ws(&net, &good).await.expect_err("locked out");
    assert_eq!(refusal_of(&err).0, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_path_and_a_post_are_not_failures() {
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let (_, good) = net.pair();
    let auth = format!("Bearer {good}");
    for (method, path, header) in [
        ("GET", "/nope", Some(auth.as_str())),
        ("GET", "/", None),
        ("POST", "/ws", Some("Bearer not-a-token")),
        ("POST", "/ws", None),
    ] {
        let answer = exchange(&net, upgrade_head(method, path, header).as_bytes()).await;
        assert_eq!(answer.status, 404, "{method} {path}");
    }
    // A 30 s lockout would refuse this if any of the above had counted.
    drop(try_ws(&net, &good).await.unwrap());
}
