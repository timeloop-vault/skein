//! The `peer` group (#1107): a stub for a peer daemon, `peer_only` for
//! everyone else.

use skein_proto::Request;
use skein_proto::peer::PeerCaller;
use skein_proto::request::PeerRequest;
use tempfile::TempDir;

use super::RequestContext;
use super::test_support::test_dispatcher;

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
async fn every_peer_command_is_not_implemented_for_a_peer() {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    for request in peer_requests() {
        let what = format!("{request:?}");
        let ctx = RequestContext::peer(Some(1), s("daemon"), Some(s("cred")));
        let r = d.dispatch_with(ctx, Request::Peer(request), None).await;
        assert_eq!(r, Err(s("not_implemented")), "{what}");
    }
}
