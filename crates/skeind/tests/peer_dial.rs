//! The real `skeind` dials its stored peer links at start (#1109), with no
//! listener of its own and no client attached.

mod common;

use common::{Daemon, READY_LIMIT, identifier};
use skein_daemon::peer_link::store::{PeerRecord, PeerStore};
use tokio::net::TcpListener;

#[tokio::test]
async fn a_stored_peer_link_is_dialed_at_start() {
    let data = tempfile::TempDir::new().unwrap();
    // The peer: a plain socket, enough to see the connection attempt.
    let peer = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let record = PeerRecord {
        daemon_id: "eeeeeeee-5555-4555-8555-555555555555".to_owned(),
        address: "127.0.0.1".to_owned(),
        port: peer.local_addr().unwrap().port(),
        key_hash: "ab".repeat(32),
        token: "not-a-real-token".to_owned(),
        label: "peer".to_owned(),
        rooms_allowed: false,
        enabled: true,
        changed_ms: 1,
    };
    PeerStore::new(data.path()).save(&record).unwrap();

    let mut daemon = Daemon::start(&identifier("peerdial"), data.path());
    let dialed = tokio::time::timeout(READY_LIMIT, peer.accept()).await;
    let stderr = daemon.stop();
    assert!(dialed.is_ok(), "no connection attempt; stderr:\n{stderr}");
}
