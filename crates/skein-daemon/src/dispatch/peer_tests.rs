//! The `peer` group (#1107): `peer_only` for everyone but a peer daemon, and
//! `mailDeliver` (#1111) and the listings (#1113,
//! `peer_rooms/tests.rs`) implemented for one.

use skein_proto::Request;
use skein_proto::peer::PeerCaller;
use skein_proto::request::PeerRequest;
use tempfile::TempDir;

use super::test_support::{test_daemon, test_dispatcher};
use super::{Dispatcher, RequestContext};

fn s(v: &str) -> String {
    v.to_owned()
}

fn peer_requests() -> Vec<PeerRequest> {
    let caller = || PeerCaller {
        room_id: s("r"),
        harness_id: Some(s("h")),
        room_name: None,
        harness_name: None,
    };
    vec![
        PeerRequest::MailDeliver {
            message_id: s("m"),
            from: caller(),
            to: s("h"),
            body: s("hi"),
            sent_ms: 1,
        },
        PeerRequest::ListRooms {},
        PeerRequest::GetRoom { room_id: s("r") },
        PeerRequest::ListHarnesses { room_id: None },
        PeerRequest::FindRoomsForPath { path: s("/p") },
        PeerRequest::CreateRoom {
            caller: caller(),
            path: s("/p"),
            branch_mode: None,
            branch: None,
            base_branch: None,
            task: s("t"),
            kind: None,
            agent: None,
            prompt: Some(s("go")),
        },
        PeerRequest::CloseRoom {
            caller: caller(),
            room_id: s("r"),
        },
        PeerRequest::OpenHarness {
            caller: caller(),
            room_id: s("r"),
            kind: None,
            agent: None,
            prompt: None,
        },
        PeerRequest::CloseHarness {
            caller: caller(),
            harness_id: s("h"),
        },
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn every_peer_command_is_peer_only_for_local_and_remote() {
    let data = TempDir::new().unwrap();
    let requests = peer_requests();
    assert_eq!(requests.len(), 9);
    let d = test_dispatcher(data.path());
    for request in requests {
        for ctx in [
            RequestContext::local(Some(1)),
            RequestContext::remote(Some(1), s("dev")),
        ] {
            let what = format!("{:?} {:?}", request, ctx.origin);
            let r = d
                .dispatch_with(ctx, Request::Peer(request.clone()), None)
                .await;
            assert_eq!(r, Err(s("peer_only")), "{what}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_room_and_harness_commands_are_not_implemented_for_a_peer() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    for request in peer_requests().split_off(5) {
        let what = format!("{request:?}");
        let ctx = RequestContext::peer(Some(1), s("daemon"), Some(s("cred")));
        let r = d.dispatch_with(ctx, Request::Peer(request), None).await;
        assert_eq!(r, Err(s("not_implemented")), "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peers_mail_reaches_the_handler() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    let ctx = RequestContext::peer(Some(1), s("daemon"), Some(s("cred")));
    let mail = Request::Peer(peer_requests().remove(0));
    // "m" is no message id.
    assert_eq!(d.dispatch_with(ctx, mail, None).await, Err(s("invalid_id")));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_an_agent_api_mail_is_answered_internal() {
    let data = TempDir::new().unwrap();
    let mut daemon = test_daemon(data.path());
    daemon.agent_api = None;
    let d = std::sync::Arc::new(Dispatcher::from_daemon(&daemon));
    let ctx = RequestContext::peer(Some(1), s("daemon"), Some(s("cred")));
    let mail = Request::Peer(peer_requests().remove(0));
    assert_eq!(d.dispatch_with(ctx, mail, None).await, Err(s("internal")));
}
