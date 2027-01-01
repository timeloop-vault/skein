//! A link this daemon dials is not part of what it accepts: two real daemons,
//! the dialer turns the setting on and off.

use std::time::{Duration, Instant};

use serde_json::Value;
use skein_client::Client;
use skein_proto::Request;
use skein_proto::peers::{PEERS_CHANGED_EVENT, PeerLinkState, PeerList, PeerMinted};
use skein_proto::request::{PeerLink, PeersRequest};

use crate::common::{READY_LIMIT, STEP, stop_cleanly};
use crate::support::{Host, connects, free_port, paired_device, request};

/// The state of `client`'s one link or credential for the daemon `peer`.
async fn state_of(client: &Client, peer: &str) -> Option<PeerLinkState> {
    let list = request(client, Request::Peers(PeersRequest::List))
        .await
        .expect("peers.list");
    let list: PeerList = serde_json::from_value(list).unwrap();
    list.peers
        .iter()
        .find(|p| p.daemon_id == peer)
        .map(|p| p.state)
}

async fn wait_live(client: &Client, peer: &str) {
    let deadline = Instant::now() + READY_LIMIT;
    while state_of(client, peer).await != Some(PeerLinkState::Live) {
        assert!(Instant::now() < deadline, "the link never went live");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_dialed_link_stays_connected_when_the_setting_goes_off() {
    let mut listening = Host::new("accept_dialed_to");
    let mut dialing = Host::new("accept_dialed_from");
    let (to, mut to_daemon) = listening.start_with(&[]).await;
    let (from, mut from_daemon) = dialing.start_with(&[]).await;
    let to_port = free_port();
    listening.accept_on(to_port);
    // A device only to learn the key hash a link pins.
    let device = paired_device(&listening, &format!("127.0.0.1:{to_port}"), "probe").await;
    let from_port = free_port();
    let from_addr = format!("127.0.0.1:{from_port}");
    dialing.accept_on(from_port);

    let minted = request(
        &to,
        Request::Peers(PeersRequest::Mint {
            peer_daemon_id: from.daemon_id().to_owned(),
            name: "from".to_owned(),
        }),
    )
    .await
    .expect("peers.mint");
    let minted: PeerMinted = serde_json::from_value(minted).unwrap();
    let link = PeerLink {
        daemon_id: to.daemon_id().to_owned(),
        address: "127.0.0.1".to_owned(),
        port: to_port,
        key_hash: device.remote.key_hash.clone(),
        token: minted.token,
        label: "to".to_owned(),
    };
    request(&from, Request::Peers(PeersRequest::Link(link)))
        .await
        .expect("peers.link");
    wait_live(&from, to.daemon_id()).await;
    wait_live(&to, from.daemon_id()).await;

    let (_, mut events) = tokio::time::timeout(STEP, from.subscribe(from.instance_id(), 0))
        .await
        .expect("subscribe timed out")
        .expect("subscribe");
    assert!(connects(&from_addr).await);
    dialing.cli_ok(&["accept", "off"]);
    assert!(!connects(&from_addr).await);

    assert_eq!(
        state_of(&from, to.daemon_id()).await,
        Some(PeerLinkState::Live)
    );
    assert_eq!(
        state_of(&to, from.daemon_id()).await,
        Some(PeerLinkState::Live)
    );
    // A pause is an event of its own: nothing about the link may precede it.
    request(
        &from,
        Request::Peers(PeersRequest::SetEnabled {
            daemon_id: to.daemon_id().to_owned(),
            enabled: false,
        }),
    )
    .await
    .expect("peers.setEnabled");
    let first: Value = tokio::time::timeout(STEP, async {
        loop {
            let event = events.recv().await.expect("the subscription ended");
            if event.event == PEERS_CHANGED_EVENT {
                return serde_json::from_str(&event.payload).unwrap();
            }
        }
    })
    .await
    .expect("no peers-changed event");
    assert_eq!(first["change"], "paused", "{first}");

    stop_cleanly(&from, &mut from_daemon).await;
    stop_cleanly(&to, &mut to_daemon).await;
}
