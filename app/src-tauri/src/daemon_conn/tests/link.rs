//! `SwapLink`: fast errors when empty, forwarding when set.

use std::sync::Arc;

use serde_json::json;
use skein_daemon::transport::DaemonLink;
use skein_proto::Reply;

use crate::daemon_conn::swap_link::{NOT_CONNECTED, SwapLink};
use crate::socket_link::SocketLink;
use crate::socket_test_support::{TestServer, read_request};

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_link_answers_at_once_with_an_error() {
    let link = SwapLink::default();
    assert_eq!(
        link.request(read_request(), None).await,
        Err(NOT_CONNECTED.to_owned())
    );
    assert_eq!(
        link.request_now(read_request(), None),
        Err(NOT_CONNECTED.to_owned())
    );
    assert_eq!(
        link.request_ordered(read_request()).await,
        Err(NOT_CONNECTED.to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_set_link_forwards_and_clearing_it_errors_again() {
    let server = TestServer::start();
    let link = SwapLink::default();
    let client = server.connect().await;
    link.set(Some(Arc::new(SocketLink::new(
        client,
        tokio::runtime::Handle::current(),
        Arc::default(),
    ))));
    assert_eq!(
        link.request(read_request(), None).await,
        Ok(Reply::Json(json!("pong")))
    );
    link.set(None);
    assert_eq!(
        link.request(read_request(), None).await,
        Err(NOT_CONNECTED.to_owned())
    );
}
