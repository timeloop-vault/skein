use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::Response;

use super::*;
use crate::dispatch::ClientStream;
use crate::event_sink::EventSink;
use crate::peer_link::store::PEERS_DIR;

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const OTHER: &str = "bbbbbbbb-0000-4000-8000-000000000003";
const TOKEN: &str = "sEcReT-peer-token";
const WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Events(Mutex<Vec<String>>);

impl EventSink for Events {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        assert_eq!(event, PEERS_CHANGED_EVENT);
        self.0.lock().push(payload);
        Ok(())
    }
}

impl Events {
    /// `(change, state, reason)` of each event so far, then forgets them.
    fn take(&self) -> Vec<(String, String, String)> {
        std::mem::take(&mut *self.0.lock())
            .iter()
            .map(|p| {
                assert!(!p.contains(TOKEN), "{p}");
                let v: Value = serde_json::from_str(p).unwrap();
                let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
                (s("change"), s("state"), s("reason"))
            })
            .collect()
    }
}

fn ev(change: &str, state: &str, reason: &str) -> (String, String, String) {
    (change.into(), state.into(), reason.into())
}

struct Idle;

impl DaemonLink for Idle {
    fn request(&self, _: Request, _: Option<ClientStream>) -> BoxFuture<'static, Response> {
        unreachable!()
    }

    fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
        unreachable!()
    }
}

/// What the fake connect step does.
#[derive(Clone, Copy)]
enum Dial {
    Hang,
    Unauthorized,
    Mismatch,
    NotRunning,
}

fn connector(dial: Dial, count: Arc<AtomicUsize>) -> Connect {
    Arc::new(move |_, hello| {
        assert_eq!(hello.daemon_id.as_deref(), Some(OWN));
        assert_eq!(hello.client_kind, skein_proto::wire::ClientKind::Daemon);
        assert_eq!(hello.capabilities, [skein_proto::wire::Capability::Peer]);
        count.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Err(match dial {
                Dial::Hang => std::future::pending().await,
                Dial::Unauthorized => ConnectError::Unauthorized,
                Dial::Mismatch => ConnectError::VersionMismatch {
                    client: 1,
                    daemon: 2,
                    message: TOKEN.into(),
                },
                Dial::NotRunning => ConnectError::NotRunning,
            })
        })
    })
}

struct Rig {
    dir: tempfile::TempDir,
    events: Arc<Events>,
    dials: Arc<AtomicUsize>,
    links: PeerLinks,
}

fn fast() -> Timings {
    Timings {
        backoff: vec![Duration::from_millis(5)],
        incompatible_retry: Duration::from_millis(5),
        stable_after: WAIT,
    }
}

fn rig_in(dir: tempfile::TempDir, dial: Dial) -> Rig {
    let events = Arc::new(Events::default());
    let dials = Arc::new(AtomicUsize::new(0));
    let links = PeerLinks::with_connect(
        dir.path(),
        OWN,
        events.clone(),
        tokio::runtime::Handle::current(),
        fast(),
        connector(dial, dials.clone()),
    );
    Rig {
        dir,
        events,
        dials,
        links,
    }
}

fn rig(dial: Dial) -> Rig {
    rig_in(tempfile::tempdir().unwrap(), dial)
}

fn peer_link(id: &str) -> PeerLink {
    PeerLink {
        daemon_id: id.into(),
        address: "host.example".into(),
        port: 7443,
        key_hash: "ab".repeat(32),
        token: TOKEN.into(),
        label: "build box".into(),
    }
}

impl Rig {
    fn entry(&self) -> PeerEntry {
        let entry = self.links.entries().remove(0);
        assert!(!format!("{entry:?}").contains(TOKEN));
        entry
    }

    fn stored(&self) -> Option<PeerRecord> {
        match PeerStore::new(self.dir.path()).load_all(OWN).0.pop()? {
            Loaded::Record(r) => Some(r),
            Loaded::Bad { .. } => None,
        }
    }

    async fn until(&self, state: PeerLinkState) {
        tokio::time::timeout(WAIT, async {
            while self.entry().state != state {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn request(&self, id: &str) -> Option<PeerCallError> {
        let call = self.links.request(id, PeerRequest::ListRooms {}, WAIT);
        call.await.err()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn operations_write_the_file_move_the_state_and_announce() {
    let rig = rig(Dial::Hang);
    rig.links.start(Arc::new(Idle));
    rig.links.link(peer_link(PEER), 5).unwrap();
    assert_eq!(rig.events.take(), [ev("linked", "connecting", "")]);
    let e = rig.entry();
    assert_eq!(e.direction, PeerDirection::Dialed);
    assert_eq!((e.state, e.changed_ms), (PeerLinkState::Connecting, 5));
    assert!(rig.stored().unwrap().enabled);
    assert_eq!(rig.request(PEER).await, Some(PeerCallError::Offline));
    assert_eq!(rig.request(OTHER).await, Some(PeerCallError::UnknownDaemon));

    assert_eq!(rig.links.set_rooms(PEER, true, 6), Ok(true));
    assert_eq!(rig.links.set_rooms(PEER, true, 7), Ok(true));
    assert_eq!(rig.links.set_rooms(OTHER, true, 7), Ok(false));
    assert_eq!(rig.events.take(), [ev("roomsOn", "", "")]);
    assert!(rig.entry().rooms_allowed);
    assert_eq!(rig.stored().unwrap().changed_ms, 6);
    rig.links.set_rooms(PEER, false, 8).unwrap();
    assert_eq!(rig.events.take(), [ev("roomsOff", "", "")]);

    rig.links.set_enabled(PEER, false, 9).unwrap();
    rig.links.set_enabled(PEER, false, 10).unwrap();
    assert_eq!(rig.events.take(), [ev("paused", "paused", "")]);
    assert_eq!(rig.entry().state, PeerLinkState::Paused);
    assert_eq!(rig.stored().unwrap().changed_ms, 9);
    rig.links.set_enabled(PEER, true, 11).unwrap();
    assert_eq!(rig.events.take(), [ev("resumed", "connecting", "")]);
    assert!(rig.stored().unwrap().enabled);

    // Linking again starts from rooms off and enabled.
    rig.links.set_rooms(PEER, true, 12).unwrap();
    rig.links.set_enabled(PEER, false, 12).unwrap();
    rig.links.link(peer_link(PEER), 13).unwrap();
    let r = rig.stored().unwrap();
    assert!(r.enabled && !r.rooms_allowed);
    rig.events.take();

    rig.links.unlink(PEER).unwrap();
    assert_eq!(rig.events.take(), [ev("unlinked", "", "")]);
    assert!(rig.links.entries().is_empty() && rig.stored().is_none());
    assert_eq!(rig.links.unlink(PEER), Err("unknown_daemon".into()));
    assert_eq!(rig.links.unlink("nope"), Err("invalid_id".into()));
    assert_eq!(
        rig.links.set_enabled(PEER, true, 1),
        Err("unknown_daemon".into())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_dialed_before_start_or_after_stop() {
    let rig = rig(Dial::Hang);
    rig.links.link(peer_link(PEER), 1).unwrap();
    assert_eq!(rig.events.take(), [ev("linked", "offline", "")]);
    assert_eq!(rig.dials.load(Ordering::SeqCst), 0);

    let link: Arc<dyn DaemonLink> = Arc::new(Idle);
    let weak = Arc::downgrade(&link);
    rig.links.start(link);
    assert_eq!(rig.events.take(), [ev("state", "connecting", "")]);
    rig.links.stop();
    rig.links.link(peer_link(OTHER), 2).unwrap();
    rig.links.start(Arc::new(Idle));
    assert_eq!(rig.events.take(), [ev("linked", "offline", "")]);
    // The link handed to `start` is released.
    tokio::time::timeout(WAIT, async {
        while weak.upgrade().is_some() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_link_stays_refused_until_linked_again() {
    let rig = rig(Dial::Unauthorized);
    rig.links.start(Arc::new(Idle));
    rig.links.link(peer_link(PEER), 1).unwrap();
    rig.until(PeerLinkState::Refused).await;
    assert_eq!(rig.entry().reason.as_deref(), Some("unauthorized"));
    assert_eq!(
        rig.events.take(),
        [
            ev("linked", "connecting", ""),
            ev("state", "refused", "unauthorized")
        ]
    );
    rig.links.set_enabled(PEER, true, 2).unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(rig.dials.load(Ordering::SeqCst), 1);
    assert_eq!(rig.events.take(), []);
    assert_eq!(rig.entry().state, PeerLinkState::Refused);
    assert_eq!(rig.request(PEER).await, Some(PeerCallError::Offline));
}

#[tokio::test(flavor = "multi_thread")]
async fn retries_announce_a_state_only_when_it_changes() {
    for (dial, state, name, error) in [
        (
            Dial::NotRunning,
            PeerLinkState::Offline,
            "offline",
            PeerCallError::Offline,
        ),
        (
            Dial::Mismatch,
            PeerLinkState::Incompatible,
            "incompatible",
            PeerCallError::Incompatible,
        ),
    ] {
        let rig = rig(dial);
        rig.links.start(Arc::new(Idle));
        rig.links.link(peer_link(PEER), 1).unwrap();
        tokio::time::timeout(WAIT, async {
            while rig.dials.load(Ordering::SeqCst) < 4 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(rig.entry().state, state);
        assert_eq!(rig.request(PEER).await, Some(error));
        assert_eq!(
            rig.events.take(),
            [ev("linked", "connecting", ""), ev("state", name, "")]
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_task_changes_nothing() {
    let rig = rig(Dial::Hang);
    rig.links.start(Arc::new(Idle));
    rig.links.link(peer_link(PEER), 1).unwrap();
    let shared = rig.links.shared.clone();
    let old = shared.state.lock().links[PEER].generation;
    assert!(shared.link_if_current(PEER, old).is_some());
    rig.links.set_enabled(PEER, false, 2).unwrap();
    rig.events.take();

    assert!(shared.link_if_current(PEER, old).is_none());
    assert!(!shared.report(PEER, old, Status::refused("revoked"), None));
    assert_eq!(rig.entry().state, PeerLinkState::Paused);
    rig.links.unlink(PEER).unwrap();
    rig.links.link(peer_link(PEER), 3).unwrap();
    assert!(!shared.report(PEER, old, Status::refused("revoked"), None));
    assert_eq!(rig.entry().state, PeerLinkState::Connecting);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_write_changes_nothing() {
    let rig = rig(Dial::Hang);
    rig.links.start(Arc::new(Idle));
    rig.links.link(peer_link(PEER), 1).unwrap();
    rig.events.take();
    // A directory where the file belongs: neither rename nor remove works.
    let path = rig.dir.path().join(PEERS_DIR).join(format!("{PEER}.json"));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let errors = [
        rig.links.link(peer_link(PEER), 2).unwrap_err(),
        rig.links.set_enabled(PEER, false, 2).unwrap_err(),
        rig.links.set_rooms(PEER, true, 2).unwrap_err(),
        rig.links.unlink(PEER).unwrap_err(),
    ];
    assert_eq!(
        errors,
        [SAVE_FAILED, SAVE_FAILED, SAVE_FAILED, DELETE_FAILED]
    );
    assert_eq!(rig.events.take(), []);
    let e = rig.entry();
    assert_eq!(
        (e.state, e.rooms_allowed, e.changed_ms),
        (PeerLinkState::Connecting, false, 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stored_and_unusable_files_are_listed_and_a_bad_one_can_be_unlinked() {
    let dir = tempfile::tempdir().unwrap();
    let mut paused = PeerRecord::from_link(peer_link(PEER), OWN, 4).unwrap();
    paused.enabled = false;
    let store = PeerStore::new(dir.path());
    store.save(&paused).unwrap();
    fs::write(
        dir.path().join(PEERS_DIR).join(format!("{OTHER}.json")),
        TOKEN,
    )
    .unwrap();
    let rig = rig_in(dir, Dial::Hang);
    rig.links.start(Arc::new(Idle));
    let entries = rig.links.entries();
    assert_eq!(entries[0].state, PeerLinkState::Paused);
    assert_eq!(entries[1].state, PeerLinkState::Refused);
    assert_eq!(entries[1].label, "daemon");
    assert_eq!(entries[1].reason.as_deref(), Some("bad_peer_file"));
    assert_eq!(rig.links.set_rooms(OTHER, true, 5), Ok(false));
    rig.links.unlink(OTHER).unwrap();
    assert_eq!(rig.events.take(), [ev("unlinked", "", "")]);
    assert_eq!(rig.links.entries().len(), 1);
    assert_eq!(rig.dials.load(Ordering::SeqCst), 0);
}

/// The real connect step against a port nothing listens on.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_host_reads_offline() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Events::default());
    let runtime = tokio::runtime::Handle::current();
    let links = PeerLinks::new(dir.path(), OWN, events.clone(), runtime, fast());
    let mut link = peer_link(PEER);
    link.address = "127.0.0.1".into();
    link.port = port;
    links.start(Arc::new(Idle));
    links.link(link, 1).unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while links.entries()[0].state != PeerLinkState::Offline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
