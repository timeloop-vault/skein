//! What happens to streams and the subscription when the connection ends or
//! the client cannot keep up (#796).

use skein_proto::streams::PtyEvent;
use skein_proto::wire::FrameKind;

use super::support::{connect, events, serve_on, serve_with, test_endpoint, within, write_request};
use super::support_streams::{
    StreamLink, drain_until_closed, ensure_running, eventually, frame, plain, raw_session,
};

fn chunk(n: usize) -> PtyEvent {
    PtyEvent::Data {
        chunk: "x".repeat(n),
    }
}

#[tokio::test]
async fn after_the_client_drops_a_held_sink_fails_and_the_subscriber_is_gone() {
    let link = StreamLink::new();
    let s = serve_on(test_endpoint(), link.clone());
    let client = connect(s.endpoint()).await;
    let (replay, rx) = within("subscribe", client.subscribe(client.instance_id(), 0))
        .await
        .unwrap();
    drop(replay);
    let (answer, items) = client.request_stream(ensure_running(), false).unwrap();
    assert!(within("answer", answer).await.is_ok());
    let sink = link.pty().await;
    assert_eq!(s.events.subscriber_count(), 1);
    sink.send(chunk(1)).unwrap();

    drop(rx);
    drop(items);
    drop(client);
    eventually("the held sink fails", || sink.send(chunk(1)).is_err()).await;
    eventually("no subscriber is left", || s.events.subscriber_count() == 0).await;
}

#[tokio::test]
async fn a_raw_disconnect_with_a_live_subscription_removes_the_subscriber() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    let mut raw = raw_session(s.endpoint()).await;
    let body = serde_json::to_vec(&skein_proto::wire::Subscribe {
        instance_id: s.events.instance_id().to_owned(),
        since: 0,
    })
    .unwrap();
    super::support::write_frame(&mut raw, FrameKind::Subscribe, 1, &body).await;
    frame(&mut raw).await;
    assert_eq!(s.events.subscriber_count(), 1);
    drop(raw);
    eventually("no subscriber is left", || s.events.subscriber_count() == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_never_reads_overruns_the_backlog_is_closed_and_others_are_served() {
    let link = StreamLink::new();
    let s = serve_with(test_endpoint(), link.clone(), events(), Some(8 * 1024));
    let mut raw = raw_session(s.endpoint()).await;
    write_request(&mut raw, 1, &ensure_running()).await;
    frame(&mut raw).await;
    let sink = link.pty().await;

    // `raw` reads nothing from here on.
    let mut failed_at = None;
    for i in 0..1_000_000 {
        if sink.send(chunk(1000)).is_err() {
            failed_at = Some(i);
            break;
        }
    }
    assert!(failed_at.is_some(), "the flood never failed");
    assert!(sink.send(chunk(1)).is_err());

    // The server closes that connection: the client reads to the end.
    drain_until_closed(&mut raw).await;

    let other = connect(s.endpoint()).await;
    assert!(within("other client", other.request(plain())).await.is_ok());
}
