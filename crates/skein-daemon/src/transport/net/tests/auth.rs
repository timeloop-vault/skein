//! The token check before the upgrade (D10, #978): every cause of a refusal
//! looks the same from outside, and nothing a refused peer sends is read as
//! the Skein protocol.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_proto::Reply;

use super::super::NetLimits;
use super::support::no_lockout;
use super::support::{RemoteLink, start};
use super::support_http::{HttpAnswer, exchange, exchange_raw, upgrade_head};
use super::support_ws::{hello_bytes, request_bytes};
use crate::transport::tests::support::FakeLink;

fn link() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!("pong")))))
}

fn ping() -> skein_proto::Request {
    skein_proto::Request::Fs(skein_proto::request::FsRequest::ReadFileText { path: "p".into() })
}

/// The head, then a hello and a request as if the upgrade had happened.
fn head_then_frames(auth: Option<&str>) -> Vec<u8> {
    let mut bytes = upgrade_head("GET", "/ws", auth).into_bytes();
    bytes.extend(hello_bytes());
    bytes.extend(request_bytes(1, &ping()));
    bytes
}

#[tokio::test(flavor = "multi_thread")]
async fn every_cause_of_a_refusal_gets_the_same_401_with_no_body_and_reads_nothing() {
    let net = start(link(), no_lockout()).await;
    let (revoked_id, revoked) = net.pair();
    net.devices
        .revoke(&revoked_id, crate::review::now_ms())
        .unwrap();
    let expired = net.pair_expired();
    let (_, good) = net.pair();
    let causes: Vec<(&str, Option<String>)> = vec![
        ("unknown token", Some("Bearer not-a-token".into())),
        (
            "a good token plus one byte",
            Some(format!("Bearer {good}x")),
        ),
        ("no header", None),
        ("empty bearer", Some("Bearer ".into())),
        ("no space", Some("Bearer".into())),
        ("wrong scheme", Some(format!("Basic {good}"))),
        ("the bare token", Some(good.clone())),
        ("revoked", Some(format!("Bearer {revoked}"))),
        ("expired", Some(format!("Bearer {expired}"))),
    ];
    let mut answers: Vec<(&str, HttpAnswer)> = Vec::new();
    for (cause, auth) in &causes {
        let (answer, raw) = exchange_raw(&net, &head_then_frames(auth.as_deref())).await;
        assert_eq!(answer.status, 401, "{cause}");
        assert_eq!(answer.header("www-authenticate"), Some("Bearer"), "{cause}");
        assert!(answer.body.is_empty(), "{cause}: body {:?}", answer.body);
        // The whole reply is that one HTTP answer: no hello reply, no frame.
        assert!(
            !String::from_utf8_lossy(&raw).contains("daemon-under-test"),
            "{cause}: a hello reply followed"
        );
        answers.push((cause, answer));
    }
    let (first_cause, first) = &answers[0];
    for (cause, answer) in &answers[1..] {
        assert_eq!(
            answer.headers, first.headers,
            "{cause} differs from {first_cause}"
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(net.link.calls(), 0, "nothing reached the handler");
    assert!(
        net.link.closed.lock().is_empty(),
        "no connection was served"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_bytes_with_a_good_token_are_the_upgrade() {
    // The control for the test above: the same bytes with a good token are
    // taken as the upgrade, so the 401s there are the token check's doing.
    let net = start(link(), NetLimits::default()).await;
    let (_, good) = net.pair();
    let mut tls = net.tls().await;
    let bytes = head_then_frames(Some(&format!("Bearer {good}")));
    tokio::io::AsyncWriteExt::write_all(&mut tls, &bytes)
        .await
        .unwrap();
    let mut buf = vec![0u8; 256];
    let n = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::io::AsyncReadExt::read(&mut tls, &mut buf),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 101"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_valid_token_on_another_path_or_a_post_is_a_404_and_never_an_upgrade() {
    let net = start(link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let auth = format!("Bearer {token}");
    for (method, path) in [
        ("GET", "/"),
        ("GET", "/ws/"),
        ("GET", "/api/x"),
        ("POST", "/ws"),
        ("PUT", "/ws"),
    ] {
        let answer = exchange(&net, upgrade_head(method, path, Some(&auth)).as_bytes()).await;
        assert_eq!(answer.status, 404, "{method} {path}");
        assert!(answer.body.is_empty(), "{method} {path}");
    }
    // A POST is 404 whatever the token: the method is checked first.
    let answer = exchange(&net, upgrade_head("POST", "/ws", None).as_bytes()).await;
    assert_eq!(answer.status, 404);
    assert_eq!(net.link.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_valid_token_on_a_plain_get_is_refused_by_the_upgrade_extractor_and_the_connection_ends()
{
    let net = start(link(), NetLimits::default()).await;
    let (_, token) = net.pair();
    let plain =
        format!("GET /ws HTTP/1.1\r\nHost: skeind\r\nAuthorization: Bearer {token}\r\n\r\n");
    // `exchange` returns only once the server closed the connection.
    let answer = exchange(&net, plain.as_bytes()).await;
    assert_eq!(answer.status, 400);
    assert_ne!(answer.status, 101);
    assert_eq!(net.link.calls(), 0);
    // The same plain GET without a token is the 401, not the 400.
    let answer = exchange(&net, b"GET /ws HTTP/1.1\r\nHost: skeind\r\n\r\n").await;
    assert_eq!(answer.status, 401);
}
