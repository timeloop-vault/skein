//! `write_chunk` is the largest outgoing message, truthfully (#978).

use skein_proto::request::FsRequest;
use skein_proto::{Reply, Request};

use super::super::NetLimits;
use super::support::{RemoteLink, start};
use super::support_ws::{FrameWs, request_bytes};
use crate::transport::tests::support::FakeLink;

#[tokio::test(flavor = "multi_thread")]
async fn no_message_is_larger_than_write_chunk_and_the_response_is_intact() {
    let limits = NetLimits {
        write_chunk: 1024,
        ..NetLimits::default()
    };
    let link = RemoteLink::new(FakeLink::answering(Ok(Reply::Bytes(vec![7u8; 10 * 1024]))));
    let net = start(link, limits).await;
    let (_, token) = net.pair();
    let mut c = FrameWs::hello(&net, &token).await;
    c.send(request_bytes(
        1,
        &Request::Fs(FsRequest::ReadFileText { path: "p".into() }),
    ))
    .await;
    let (channel, response) = c.response().await;
    assert_eq!(channel, 1);
    assert!(
        response == Ok(Reply::Bytes(vec![7u8; 10 * 1024])),
        "the payload changed on the way"
    );
    assert!(c.binary > 5, "split over several messages: {}", c.binary);
    assert!(c.largest <= 1024, "a message of {} bytes", c.largest);
}
