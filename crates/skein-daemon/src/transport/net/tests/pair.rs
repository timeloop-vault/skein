//! `POST /pair` (#979): the one-time code traded for a device token on the
//! same port as `/ws`. Nothing here prints a code or a token.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use skein_proto::Reply;

use super::super::NetLimits;
use super::support::{Net, RemoteLink, no_lockout, refusal_of, start};
use super::support_http::{HttpAnswer, eventually, exchange, exchange_early_close};
use super::support_log::Captured;
use super::support_ws::try_ws;
use crate::review::now_ms;
use crate::transport::tests::support::FakeLink;

const REFUSED: &str = r#"{"error":"pairing_refused"}"#;
const INVALID_NAME: &str = r#"{"error":"invalid_name"}"#;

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

/// Any method on `/pair` with a raw body, one request per connection.
async fn send(net: &Net, method: &str, body: &[u8]) -> HttpAnswer {
    exchange(net, &request_bytes(method, body)).await
}

fn post_bytes(body: &[u8]) -> Vec<u8> {
    request_bytes("POST", body)
}

fn request_bytes(method: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "{method} /pair HTTP/1.1\r\nHost: skeind\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

async fn post_raw(net: &Net, body: &[u8]) -> HttpAnswer {
    send(net, "POST", body).await
}

async fn post(net: &Net, code: &str, name: Option<&str>) -> HttpAnswer {
    let mut body = json!({ "code": code });
    if let Some(name) = name {
        body["deviceName"] = json!(name);
    }
    post_raw(net, body.to_string().as_bytes()).await
}

fn open(net: &Net, name: Option<&str>, expires_in_secs: Option<u64>) -> String {
    net.devices
        .open_pairing(name.map(str::to_owned), expires_in_secs, now_ms())
        .unwrap()
        .code
        .expose()
        .to_owned()
}

fn body_json(answer: &HttpAnswer) -> Value {
    serde_json::from_slice(&answer.body).unwrap()
}

fn name_of(net: &Net, device_id: &str) -> String {
    net.devices
        .list()
        .unwrap()
        .into_iter()
        .find(|d| d.id == device_id)
        .expect("the device is stored")
        .name
}

#[tokio::test(flavor = "multi_thread")]
async fn case1_a_good_code_pairs_a_device_whose_token_then_connects() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, None, None);
    let answer = post(&net, &code, Some("my phone")).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.header("content-type"), Some("application/json"));
    assert_eq!(answer.header("cache-control"), Some("no-store"));
    let body = body_json(&answer);
    let info = crate::transport::tests::support::info();
    assert_eq!(body["daemonId"], info.daemon_id);
    assert_eq!(body["hostName"], info.host_name);
    let device_id = body["deviceId"].as_str().unwrap();
    let token = body["token"].as_str().unwrap();
    assert_ne!(token, "");
    assert_eq!(body.as_object().unwrap().len(), 4);
    assert_eq!(name_of(&net, device_id), "my phone");
    // The full round: the returned token upgrades.
    net.ws(Some(token)).await.expect("the new token connects");
}

#[tokio::test(flavor = "multi_thread")]
async fn case2_the_code_is_single_use() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, None, None);
    assert_eq!(post(&net, &code, None).await.status, 200);
    let again = post(&net, &code, None).await;
    assert_eq!(again.status, 403);
    assert_eq!(String::from_utf8_lossy(&again.body), REFUSED);
}

#[tokio::test(flavor = "multi_thread")]
async fn case3_no_pairing_a_wrong_code_and_an_expired_one_answer_identically() {
    let net = start(link(), no_lockout()).await;
    let none = post(&net, "some-code", None).await;

    let _ = open(&net, None, None);
    let wrong = post(&net, "not-the-code", None).await;

    let long_ago = now_ms() - 2 * crate::devices::PAIRING_CODE_TTL_MS;
    let stale = net
        .devices
        .open_pairing(None, None, long_ago)
        .unwrap()
        .code
        .expose()
        .to_owned();
    let expired = post(&net, &stale, None).await;

    for (what, a) in [("none", &none), ("wrong", &wrong), ("expired", &expired)] {
        assert_eq!(a.status, 403, "{what}");
        assert_eq!(a.header("content-type"), Some("application/json"), "{what}");
        assert_eq!(String::from_utf8_lossy(&a.body), REFUSED, "{what}");
    }
    assert_eq!(none.headers, wrong.headers);
    assert_eq!(none.headers, expired.headers);
    assert_eq!(none.body, wrong.body);
    assert_eq!(none.body, expired.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn case4_a_wrong_code_does_not_consume_the_pairing() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, None, None);
    assert_eq!(post(&net, "wrong", None).await.status, 403);
    assert_eq!(post(&net, &code, None).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn case5_the_hosts_name_wins_and_the_default_is_device() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, Some("host-chosen"), None);
    let answer = post(&net, &code, Some("client-chosen")).await;
    assert_eq!(answer.status, 200);
    let id = body_json(&answer)["deviceId"].as_str().unwrap().to_owned();
    assert_eq!(name_of(&net, &id), "host-chosen");

    let code = open(&net, None, None);
    let answer = post(&net, &code, None).await;
    assert_eq!(answer.status, 200);
    let id = body_json(&answer)["deviceId"].as_str().unwrap().to_owned();
    assert_eq!(name_of(&net, &id), "device");
}

#[tokio::test(flavor = "multi_thread")]
async fn case6_a_bad_client_name_is_400_spends_nothing_and_locks_nobody_out() {
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let code = open(&net, None, None);
    for bad in ["", "tab\there", "nul\u{0}x"] {
        let answer = post(&net, &code, Some(bad)).await;
        assert_eq!(answer.status, 400, "{bad:?}");
        assert_eq!(String::from_utf8_lossy(&answer.body), INVALID_NAME);
        assert_eq!(answer.header("content-type"), Some("application/json"));
    }
    // Not a failure: the same code, a good name, is not 429 and succeeds.
    let answer = post(&net, &code, Some("fine")).await;
    assert_eq!(answer.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn case7_unreadable_bodies_are_400_with_no_body() {
    let net = start(link(), no_lockout()).await;
    let _ = open(&net, None, None);
    let big = format!(r#"{{"code":"{}"}}"#, "a".repeat(5000));
    let cases: [(&str, &[u8]); 3] = [
        ("empty", b""),
        ("not json", b"{nope"),
        ("no code", br#"{"deviceName":"x"}"#),
    ];
    for (what, body) in cases {
        let answer = post_raw(&net, body).await;
        assert_eq!(answer.status, 400, "{what}");
        assert!(answer.body.is_empty(), "{what}");
    }
    // Over 4096: refused from the declared length. The server may answer and
    // close while the client is still writing (a short body would instead get
    // no answer until the connection times out), so judge only what arrived.
    let answer = exchange_early_close(&net, &post_bytes(big.as_bytes())).await;
    assert_eq!(answer.status, 400, "over 4096");
    assert!(answer.body.is_empty(), "over 4096");
}

#[tokio::test(flavor = "multi_thread")]
async fn case8_only_post_is_routed() {
    let net = start(link(), no_lockout()).await;
    for method in ["GET", "PUT"] {
        assert_eq!(send(&net, method, b"").await.status, 404, "{method}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn case9_a_failure_locks_out_even_the_right_code() {
    // 30 s: no machine stall makes the lockout end before the next request.
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let code = open(&net, None, None);
    assert_eq!(post(&net, "wrong", None).await.status, 403);
    let blocked = post(&net, &code, None).await;
    assert_eq!(blocked.status, 429);
    let retry: u64 = blocked.header("retry-after").unwrap().parse().unwrap();
    assert!(retry >= 1);
    assert!(net.devices.list().unwrap().is_empty(), "nothing was paired");
}

#[tokio::test(flavor = "multi_thread")]
async fn case9b_the_right_code_pairs_once_the_lockout_delay_has_passed() {
    // No assertion depends on when a request lands: it polls until the code
    // pairs and checks that was not before the delay. The pairing stays open
    // meanwhile, and blocked polls are not failures, so they do not extend it.
    let net = start(link(), limits(Duration::from_millis(1500))).await;
    let code = open(&net, None, None);
    let began = Instant::now();
    assert_eq!(post(&net, "wrong", None).await.status, 403);
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_secs(60), "never paired");
        let answer = post(&net, &code, None).await;
        if answer.status == 200 {
            break;
        }
        assert_eq!(answer.status, 429);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The lockout began after `began`, so it cannot have ended before this.
    assert!(began.elapsed() >= Duration::from_millis(1500));
}

#[tokio::test(flavor = "multi_thread")]
async fn case10_the_limiter_is_shared_between_pair_and_ws() {
    // A failed /pair locks out /ws.
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let (_, good) = net.pair();
    assert_eq!(post(&net, "wrong", None).await.status, 403);
    let err = try_ws(&net, &good).await.expect_err("locked out");
    assert_eq!(refusal_of(&err).0, 429);

    // A failed /ws locks out /pair.
    let net = start(link(), limits(Duration::from_secs(30))).await;
    let code = open(&net, None, None);
    let err = try_ws(&net, "not-a-token").await.expect_err("refused");
    assert_eq!(refusal_of(&err).0, 401);
    assert_eq!(post(&net, &code, None).await.status, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn case11_a_pairing_with_an_expiry_gives_a_token_with_one() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, None, Some(3600));
    let answer = post(&net, &code, None).await;
    assert_eq!(answer.status, 200);
    let id = body_json(&answer)["deviceId"].as_str().unwrap().to_owned();
    let row = net
        .devices
        .list()
        .unwrap()
        .into_iter()
        .find(|d| d.id == id)
        .unwrap();
    assert!(row.expires_ms.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn case12_neither_the_code_nor_the_token_is_logged() {
    let captured = Captured::global();
    let net = start(link(), no_lockout()).await;
    let wrong = "a-wrong-code-0123456789abcdef";
    let code = open(&net, None, None);
    assert_eq!(post(&net, wrong, None).await.status, 403);
    let answer = post(&net, &code, None).await;
    assert_eq!(answer.status, 200);
    let body = body_json(&answer);
    let token = body["token"].as_str().unwrap().to_owned();
    let device_id = body["deviceId"].as_str().unwrap().to_owned();
    let lines = captured.lines();
    for line in &lines {
        assert!(!line.contains(&code), "the code was logged: {line}");
        assert!(!line.contains(wrong), "a presented code was logged: {line}");
        assert!(!line.contains(&token), "the token was logged: {line}");
    }
    let wanted = format!("device_id={device_id}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("device paired") && l.contains(&wanted)),
        "the success is logged with the device id"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn case13_every_answer_says_no_store() {
    let net = start(link(), no_lockout()).await;
    let code = open(&net, None, None);
    let answers = [
        ("collapsed 403", post(&net, "wrong", None).await, 403),
        ("invalid_name", post(&net, &code, Some("")).await, 400),
        ("bare 400", post_raw(&net, b"{nope").await, 400),
        ("200", post(&net, &code, None).await, 200),
    ];
    for (what, answer, status) in answers {
        assert_eq!(answer.status, status, "{what}");
        assert_eq!(answer.header("cache-control"), Some("no-store"), "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn case14_a_client_that_closes_after_sending_still_pairs_exactly_once() {
    use tokio::io::AsyncWriteExt;

    let net = start(link(), limits(Duration::from_secs(30))).await;
    let code = open(&net, None, None);
    // Shows only this: a client that sends a complete request and closes
    // without reading the answer is paired exactly once and its code is spent.
    // It does not prove the redeem is detached from the connection, because
    // the pause below lets the answer be written first; proving that would
    // need a hook that stalls `redeem`.
    let mut tls = net.tls().await;
    let body = json!({ "code": code }).to_string();
    tls.write_all(&post_bytes(body.as_bytes())).await.unwrap();
    tls.flush().await.unwrap();
    // Observed: closing in the same instant loses the request before the
    // handler has read the body (hyper drops it on the peer's EOF), so nothing
    // is spent or recorded and the code still redeems. The pause lets the
    // server read the request; the close then lands while the redeem runs.
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(tls);
    // The pairing was spent and the device stored, answer or no answer.
    eventually("the dropped redeem stored its device", || {
        net.devices.list().unwrap().len() == 1
    })
    .await;
    // The code is spent. A 403, not a 429: the dropped request was not
    // recorded as a failure (with a 30 s base a failure would lock this out).
    let again = post(&net, &code, None).await;
    assert_eq!(again.status, 403);
    assert_eq!(String::from_utf8_lossy(&again.body), REFUSED);
    assert_eq!(net.devices.list().unwrap().len(), 1);
}
