//! The two ends of the dialer tests (#1109): `SideB` is a whole daemon behind
//! a real `NetListener`, `SideA` a real `PeerLinks` over a temp data dir that
//! dials it with the real client. `Proxy` sits between them to count
//! connection attempts.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::peers::{PEERS_CHANGED_EVENT, PeerEntry, PeerLinkState};
use skein_proto::request::PeerLink;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::super::{NetConfig, NetListener, server_config};
use super::peer_support::{fast_sweep, pong};
use super::support::RemoteLink;
use super::support_http::eventually;
use crate::daemon::Daemon;
use crate::dispatch::Dispatcher;
use crate::dispatch::test_support::test_daemon;
use crate::event_sink::EventSink;
use crate::peer_link::{PeerLinks, Timings};
use crate::tls_identity::TlsIdentity;
use crate::transport::tests::support::{FakeLink, within};
use crate::transport::{DaemonLink, HelloInfo, InProcessLink};

/// A's daemon id where A is not a whole daemon.
pub const A_ID: &str = "cccccccc-3333-4333-8333-333333333333";
/// A daemon id that is neither side's.
pub const OTHER_ID: &str = "dddddddd-4444-4444-8444-444444444444";

/// The first and only backoff step of side A.
pub const BACKOFF: Duration = Duration::from_millis(50);
/// Long enough for a dialer that still retries to have done so many times.
pub const QUIET: Duration = Duration::from_millis(600);

pub fn now() -> i64 {
    crate::review::now_ms()
}

fn fast() -> Timings {
    Timings {
        backoff: vec![BACKOFF],
        incompatible_retry: BACKOFF,
        stable_after: Duration::from_secs(60),
    }
}

/// The real dispatcher of `daemon` as a link handler.
pub fn dispatcher_link(daemon: &Daemon) -> Arc<dyn DaemonLink> {
    Arc::new(InProcessLink::new(Arc::new(Dispatcher::from_daemon(
        daemon,
    ))))
}

/// A recording link that answers every request with `"pong"`.
pub fn recorder() -> Arc<RemoteLink> {
    RemoteLink::new(FakeLink::answering(pong()))
}

/// The listening daemon.
pub struct SideB {
    pub daemon: Daemon,
    pub id: String,
    pub addr: SocketAddr,
    pub key_hash: String,
    identity: TlsIdentity,
    handler: Arc<dyn DaemonLink>,
    running: Option<(oneshot::Sender<()>, JoinHandle<()>)>,
    dir: tempfile::TempDir,
}

impl SideB {
    /// A listener over the daemon's own dispatcher.
    pub async fn start() -> Self {
        Self::build(None).await
    }

    /// A listener over `handler` instead.
    pub async fn with_handler(handler: Arc<dyn DaemonLink>) -> Self {
        Self::build(Some(handler)).await
    }

    async fn build(handler: Option<Arc<dyn DaemonLink>>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let daemon = test_daemon(dir.path());
        let identity = TlsIdentity::load_or_create(dir.path()).unwrap();
        let handler = handler.unwrap_or_else(|| dispatcher_link(&daemon));
        let mut b = Self {
            id: daemon.identity.daemon_id.clone(),
            addr: "127.0.0.1:0".parse().unwrap(),
            key_hash: identity.spki_sha256_hex().to_owned(),
            daemon,
            identity,
            handler,
            running: None,
            dir,
        };
        b.listen().await;
        b
    }

    /// Serves on the last port (any free one the first time).
    pub async fn listen(&mut self) {
        let addr = self.addr;
        let claimed = within("bind", async {
            loop {
                match NetListener::bind(addr).await {
                    Ok(claimed) => return claimed,
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                }
            }
        })
        .await;
        self.addr = claimed.local_addr().unwrap();
        let listener = claimed.attach(
            Arc::clone(&self.handler),
            HelloInfo {
                build: "b".to_owned(),
                daemon_id: self.id.clone(),
                host_name: "b-host".to_owned(),
            },
            Arc::clone(&self.daemon.event_seq),
            Some(Arc::clone(&self.daemon.clients)),
            NetConfig {
                devices: self.daemon.devices.clone(),
                tls: server_config(&self.identity).unwrap(),
                limits: fast_sweep(),
            },
        );
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(listener.serve_until(async {
            let _ = stopped.await;
        }));
        self.running = Some((stop, task));
    }

    /// Stops the listener and every connection.
    pub async fn stop(&mut self) {
        let (stop, task) = self.running.take().expect("listening");
        let _ = stop.send(());
        within("the listener stops", task).await.unwrap();
    }

    /// Listens again over `handler`.
    pub async fn serve_over(&mut self, handler: Arc<dyn DaemonLink>) {
        self.stop().await;
        self.handler = handler;
        self.listen().await;
    }

    /// A new daemon over the same data dir, listening at the same address.
    pub async fn restart(&mut self) {
        self.stop().await;
        self.daemon.shutdown();
        self.daemon = test_daemon(self.dir.path());
        self.handler = dispatcher_link(&self.daemon);
        self.listen().await;
    }

    /// Stops the daemon asking its peers for their rooms, for a test that
    /// counts what reaches a peer's handler.
    pub fn no_listing(&self) {
        self.daemon.peer_refresher.stop();
    }

    /// A credential for the daemon `peer`; returns its token.
    pub fn mint(&self, peer: &str, minted_by: Option<&str>) -> String {
        self.daemon
            .devices
            .mint_peer(&self.id, peer, "peer", minted_by, now())
            .unwrap()
            .token
            .expose()
            .to_owned()
    }

    /// The router's connection id of the peer daemon `peer`.
    pub fn peer_of(&self, peer: &str) -> Option<u64> {
        self.daemon.clients.daemon_peer(peer).map(|p| p.id())
    }

    pub async fn has_peer(&self, peer: &str, present: bool) {
        eventually("the peer's registration", || {
            self.peer_of(peer).is_some() == present
        })
        .await;
    }

    /// The link record that dials this daemon at `port`.
    pub fn link_at(&self, port: u16, token: &str) -> PeerLink {
        PeerLink {
            daemon_id: self.id.clone(),
            address: "127.0.0.1".to_owned(),
            port,
            key_hash: self.key_hash.clone(),
            token: token.to_owned(),
            label: "side b".to_owned(),
        }
    }
}

impl Drop for SideB {
    fn drop(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort();
        }
    }
}

/// The `peers-changed` payloads of side A.
#[derive(Default)]
pub struct Events(Mutex<Vec<String>>);

impl EventSink for Events {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        assert_eq!(event, PEERS_CHANGED_EVENT);
        self.0.lock().push(payload);
        Ok(())
    }
}

impl Events {
    pub fn raw(&self) -> Vec<String> {
        self.0.lock().clone()
    }

    /// `(change, state)` of each event so far.
    pub fn changes(&self) -> Vec<(String, String)> {
        self.raw()
            .iter()
            .map(|p| {
                let v: Value = serde_json::from_str(p).unwrap();
                let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
                (s("change"), s("state"))
            })
            .collect()
    }
}

/// The dialing daemon.
pub struct SideA {
    pub dir: tempfile::TempDir,
    pub id: String,
    pub links: Arc<PeerLinks>,
    pub events: Arc<Events>,
    handler: Arc<dyn DaemonLink>,
}

fn links(dir: &Path, id: &str, events: &Arc<Events>) -> Arc<PeerLinks> {
    Arc::new(PeerLinks::new(
        dir,
        id,
        events.clone(),
        tokio::runtime::Handle::current(),
        fast(),
    ))
}

impl SideA {
    /// Built and started, with no link yet. `handler` gets B's requests.
    pub fn start(id: &str, handler: Arc<dyn DaemonLink>) -> Self {
        Self::over(tempfile::tempdir().unwrap(), id, handler)
    }

    /// The same over an existing data dir.
    pub fn over(dir: tempfile::TempDir, id: &str, handler: Arc<dyn DaemonLink>) -> Self {
        let events = Arc::new(Events::default());
        let links = links(dir.path(), id, &events);
        links.start(Arc::clone(&handler));
        Self {
            dir,
            id: id.to_owned(),
            links,
            events,
            handler,
        }
    }

    /// Drops the links and builds new ones from the same data dir.
    pub fn restart(&mut self) {
        self.links.stop();
        self.events = Arc::new(Events::default());
        self.links = links(self.dir.path(), &self.id, &self.events);
        self.links.start(Arc::clone(&self.handler));
    }

    pub fn entry(&self) -> PeerEntry {
        self.links.entries().remove(0)
    }

    /// Waits for the one link to be in `state`, with `reason` when refused.
    pub async fn reaches(&self, state: PeerLinkState, reason: Option<&str>) {
        eventually(&format!("state {state:?} {reason:?}"), || {
            let e = self.entry();
            e.state == state && e.reason.as_deref() == reason
        })
        .await;
    }

    pub async fn live(&self) {
        self.reaches(PeerLinkState::Live, None).await;
    }

    pub async fn refused(&self, reason: &str) {
        self.reaches(PeerLinkState::Refused, Some(reason)).await;
    }
}

/// A TCP relay to `upstream` that counts the connections it accepts.
pub struct Proxy {
    pub port: u16,
    accepted: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Proxy {
    pub async fn to(upstream: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let count = accepted.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut from, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    if let Ok(mut to) = TcpStream::connect(upstream).await {
                        let _ = tokio::io::copy_bidirectional(&mut from, &mut to).await;
                    }
                });
            }
        });
        Self {
            port,
            accepted,
            task,
        }
    }

    pub fn accepted(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }

    /// No further attempt over many backoff periods.
    pub async fn stays_at(&self, count: usize) {
        assert_eq!(self.accepted(), count, "connection attempts");
        tokio::time::sleep(QUIET).await;
        assert_eq!(self.accepted(), count, "the dialer dialed again");
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// B, a proxy to it, and an A linked to it and live.
pub async fn linked() -> (SideB, Proxy, SideA, Arc<RemoteLink>) {
    let b = SideB::start().await;
    b.no_listing();
    let proxy = Proxy::to(b.addr).await;
    let got = recorder();
    let a = SideA::start(A_ID, got.clone());
    let token = b.mint(A_ID, None);
    a.links.link(b.link_at(proxy.port, &token), now()).unwrap();
    a.live().await;
    b.has_peer(A_ID, true).await;
    (b, proxy, a, got)
}
