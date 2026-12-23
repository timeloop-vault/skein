//! The `peers` and `peer` groups (#1107) are closed: every command answers
//! `not_implemented`, whoever asks.

use std::sync::Arc;

use skein_proto::Request;
use skein_proto::peer::PeerCaller;
use skein_proto::request::{PeerLink, PeerRequest, PeersRequest};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{ConnectionOrigin, Dispatcher, RequestContext};

fn s(v: &str) -> String {
    v.to_owned()
}

fn peers_requests() -> Vec<PeersRequest> {
    vec![
        PeersRequest::Mint {
            peer_daemon_id: s("d"),
            name: s("laptop"),
        },
        PeersRequest::Link(PeerLink {
            daemon_id: s("d"),
            address: s("box"),
            port: 7777,
            key_hash: s("ab"),
            token: s("t"),
            label: s("Box"),
        }),
        PeersRequest::Unlink { daemon_id: s("d") },
        PeersRequest::SetEnabled {
            daemon_id: s("d"),
            enabled: true,
        },
        PeersRequest::List,
        PeersRequest::SetRooms {
            daemon_id: s("d"),
            allowed: true,
        },
        PeersRequest::Revoke {
            daemon_id: s("d"),
            credential_id: None,
        },
    ]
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

fn origins() -> [ConnectionOrigin; 2] {
    [
        ConnectionOrigin::Local,
        ConnectionOrigin::Remote {
            device_id: s("dev"),
        },
    ]
}

async fn assert_closed(d: &Arc<Dispatcher>, requests: Vec<Request>) {
    for request in requests {
        for origin in origins() {
            let what = format!("{} from {origin:?}", request.name());
            let ctx = RequestContext {
                client: Some(1),
                origin,
            };
            let r = d.dispatch_with(ctx, request.clone(), None).await;
            assert_eq!(r, Err(s("not_implemented")), "{what}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_peers_command_is_not_implemented_for_local_and_remote() {
    let data = TempDir::new().unwrap();
    let requests = peers_requests();
    assert_eq!(requests.len(), 7);
    let d = test_dispatcher(data.path());
    assert_closed(&d, requests.into_iter().map(Request::Peers).collect()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_peer_command_is_not_implemented_for_local_and_remote() {
    let data = TempDir::new().unwrap();
    let requests = peer_requests();
    assert_eq!(requests.len(), 9);
    let d = test_dispatcher(data.path());
    assert_closed(&d, requests.into_iter().map(Request::Peer).collect()).await;
}
