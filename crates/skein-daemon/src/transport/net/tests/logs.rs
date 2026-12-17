//! The token never reaches the log (D10, #978), but the cause does.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_proto::Reply;
use tokio::io::AsyncWriteExt;

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_http::{parse_answer, read_to_end_lenient, upgrade_head};
use super::support_log::Captured;
use super::support_ws::FrameWs;
use crate::transport::tests::support::{FakeLink, within};

#[tokio::test(flavor = "multi_thread")]
async fn neither_a_refused_nor_an_accepted_token_is_logged() {
    let captured = Captured::global();
    let link: Arc<RemoteLink> = RemoteLink::new(FakeLink::answering(Ok(Reply::Json(json!(1)))));
    let net = start(link, NetLimits::default()).await;
    let (device_id, good) = net.pair();
    let bad = "an-unknown-token-0123456789abcdef".to_owned();

    // The refused one, by hand, to learn the client's own port: the log line
    // names the peer, so that port picks this test's line out.
    let mut tls = net.tls().await;
    let port = tls.get_ref().0.local_addr().unwrap().port();
    let head = upgrade_head("GET", "/ws", Some(&format!("Bearer {bad}")));
    tls.write_all(head.as_bytes()).await.unwrap();
    let answer = parse_answer(&read_to_end_lenient(&mut tls).await);
    assert_eq!(answer.status, 401);

    let mut c = FrameWs::hello(&net, &good).await;
    c.ws.close(None).await.unwrap();
    c.until_end().await;
    let ended = format!("device_id={device_id}");
    within("the connection end is logged", async {
        while !captured
            .lines()
            .iter()
            .any(|l| l.contains("network connection ended") && l.contains(&ended))
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;

    let lines = captured.lines();
    for line in &lines {
        assert!(!line.contains(&bad), "refused token logged: {line}");
        assert!(!line.contains(&good), "accepted token logged: {line}");
        assert!(
            !line.to_ascii_lowercase().contains("authorization"),
            "authorization header logged: {line}"
        );
    }
    let peer = format!("peer=127.0.0.1:{port}");
    let refused = lines
        .iter()
        .find(|l| l.contains("network upgrade refused") && l.contains(&peer))
        .expect("the refusal is logged with the peer");
    assert!(refused.contains("cause=\"unknown\""), "{refused}");
    let accepted = lines
        .iter()
        .find(|l| l.contains("network connection accepted") && l.contains(&ended))
        .expect("the accept is logged with the device");
    assert!(accepted.contains("peer=127.0.0.1:"), "{accepted}");
}
