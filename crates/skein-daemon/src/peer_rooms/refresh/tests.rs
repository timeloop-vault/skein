//! The refresher alone, over links that are never started: what it drops
//! without any peer to ask. Fetching is tested over two daemons in
//! `transport/net/tests/peer_rooms.rs`.

use std::path::Path;

use super::*;
use crate::client_router::ClientRouter;
use crate::daemon::test_runtime;
use crate::devices::Devices;
use crate::dispatch::test_support::test_daemon;
use crate::event_sink::EventSink;
use crate::peer_link::{PeerLinks, Timings as LinkTimings};

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const LINKED: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const GONE: &str = "aaaaaaaa-0000-4000-8000-000000000003";

struct Quiet;

impl EventSink for Quiet {
    fn emit_json(&self, _: &str, _: String) -> Result<(), String> {
        Ok(())
    }
}

fn cache() -> CachedRooms {
    CachedRooms {
        rooms: Vec::new(),
        has_more: false,
        unreadable_rooms: 0,
        as_of_ms: 1,
    }
}

/// A refresher that ticks fast, over a db with a cache for a linked daemon
/// and for one that is not.
fn refresher(dir: &Path, clients: Arc<ClientRouter>) -> (Arc<Database>, Devices, Refresher) {
    let db = Arc::new(Database::open(&dir.join("skein.db")).unwrap());
    let devices = Devices::new(Arc::clone(&db));
    devices.mint_peer(OWN, LINKED, "peer", None, 1).unwrap();
    for id in [LINKED, GONE] {
        db.store_peer_rooms(id, &cache()).unwrap();
    }
    let links = Arc::new(PeerLinks::new(
        dir,
        OWN,
        Arc::new(Quiet),
        test_runtime(),
        LinkTimings::default(),
    ));
    let refresher = Refresher::new(
        Arc::clone(&db),
        PeerRoute::new(Arc::clone(&links), clients),
        PeerDirectory::new(links, devices.clone()),
        &test_runtime(),
        Timings {
            interval: Duration::from_millis(10),
            timeout: Duration::from_millis(10),
        },
    );
    (db, devices, refresher)
}

async fn cached_becomes(db: &Database, ids: &[&str]) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while db.cached_peer_ids().unwrap() != ids {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the caches");
}

#[tokio::test]
async fn the_start_and_each_tick_drop_the_caches_of_unlinked_daemons() {
    let dir = tempfile::tempdir().unwrap();
    // Any router will do: nothing is connected.
    let daemon_dir = tempfile::tempdir().unwrap();
    let clients = Arc::clone(&test_daemon(daemon_dir.path()).clients);
    let (db, devices, refresher) = refresher(dir.path(), clients);
    refresher.start();
    cached_becomes(&db, &[LINKED]).await;
    // Revoked with no hook bound: only a tick can notice.
    devices.revoke_peer(LINKED, None, 2).unwrap();
    cached_becomes(&db, &[]).await;
}

#[tokio::test]
async fn told_of_listing_disabled_it_drops_the_cache_without_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let daemon_dir = tempfile::tempdir().unwrap();
    let clients = Arc::clone(&test_daemon(daemon_dir.path()).clients);
    // Not started: no tick prunes, and nothing can be asked.
    let (db, _devices, refresher) = refresher(dir.path(), clients);
    refresher.wake_disabled(LINKED);
    cached_becomes(&db, &[GONE]).await;
}
