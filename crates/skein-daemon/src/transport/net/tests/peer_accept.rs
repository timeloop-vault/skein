//! A linked daemon may neither read nor change the accept setting (#1208).

use std::sync::Arc;

use skein_proto::Request;
use skein_proto::request::AcceptRequest;

use super::peer_support::{OWN, PEER, fast_sweep, good_hello, own_info, pong, say};
use super::support::{RemoteLink, start_full};
use super::support_ws::request_bytes;
use crate::dispatch::Dispatcher;
use crate::dispatch::test_support::test_daemon;
use crate::transport::InProcessLink;
use crate::transport::tests::support::FakeLink;

#[tokio::test(flavor = "multi_thread")]
async fn a_linked_daemon_is_refused_local_only() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = test_daemon(dir.path());
    // It would ask the peer for its rooms, between the responses read below.
    daemon.peer_refresher.stop();
    let dispatcher = Arc::new(Dispatcher::from_daemon(&daemon));
    let net = start_full(
        Arc::new(InProcessLink::new(dispatcher)),
        RemoteLink::new(FakeLink::answering(pong())),
        fast_sweep(),
        None,
        own_info(),
        Some(Arc::clone(&daemon.clients)),
    )
    .await;
    let (_, token) = net.mint_peer(OWN, PEER, None);
    let (mut c, reply) = say(&net, &token, good_hello()).await;
    assert_eq!(reply["status"], "ok", "{reply}");
    let before = daemon.accept.status();

    let change = AcceptRequest::Set {
        enabled: Some(true),
        address: Some("127.0.0.1".to_owned()),
        port: None,
        workspace_root: None,
    };
    for (channel, asked) in [(2, AcceptRequest::Status), (3, change)] {
        c.send(request_bytes(channel, &Request::Accept(asked)))
            .await;
        assert_eq!(c.response().await, (channel, Err("local_only".to_owned())));
    }
    assert_eq!(daemon.accept.status(), before);
    assert!(!before.enabled);
}
