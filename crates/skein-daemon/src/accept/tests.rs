//! [`AcceptService`] against real loopback sockets.

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use parking_lot::Mutex;
use skein_proto::accept::{AcceptState, AcceptStatus};
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::net::PreparedNet;
use super::platform::DATA_DIR_NOT_PRIVATE;
use super::settings::{self, AcceptSettings};
use super::{AcceptChange, AcceptDeps, AcceptService, ListenCheck, StartListen};
use crate::daemon::Daemon;
use crate::dispatch::Dispatcher;
use crate::dispatch::test_support::test_daemon;
use crate::transport::{HelloInfo, InProcessLink};

#[path = "refusal_tests.rs"]
mod refusal;

#[path = "state_tests.rs"]
mod state;

struct Fixture {
    daemon: Daemon,
    service: Arc<AcceptService>,
    data: TempDir,
}

impl Fixture {
    /// A service of its own over a built daemon, so the platform gate and the
    /// retry delay are the test's.
    fn new(refusal: Option<&'static str>, stored: Option<AcceptSettings>) -> Self {
        Self::with_check(Arc::new(move || refusal), stored)
    }

    fn with_check(refusal: ListenCheck, stored: Option<AcceptSettings>) -> Self {
        Self::with_retry(refusal, stored, Duration::from_millis(20))
    }

    fn with_retry(
        refusal: ListenCheck,
        stored: Option<AcceptSettings>,
        retry_every: Duration,
    ) -> Self {
        let data = TempDir::new().unwrap();
        if let Some(stored) = stored {
            settings::save(data.path(), &stored).unwrap();
        }
        let daemon = test_daemon(data.path());
        let service = Arc::new(AcceptService::new(AcceptDeps {
            data_dir: data.path().to_path_buf(),
            workspaces: daemon.workspaces.clone(),
            devices: daemon.devices.clone(),
            events: Arc::clone(&daemon.event_seq),
            clients: Arc::clone(&daemon.clients),
            refusal,
            retry_every,
        }));
        Self {
            daemon,
            service,
            data,
        }
    }

    fn start(&self) {
        self.start_with(None);
    }

    /// [`Self::start`], with `--listen`'s bound port when given.
    fn start_with(&self, prepared: Option<PreparedNet>) {
        self.start_with_listen(prepared.into());
    }

    fn start_with_listen(&self, listen: StartListen) {
        let dispatcher = Arc::new(Dispatcher::from_daemon(&self.daemon));
        let info = HelloInfo {
            build: "test".to_owned(),
            daemon_id: self.daemon.identity.daemon_id.clone(),
            host_name: "host".to_owned(),
        };
        let link = Arc::new(InProcessLink::new(dispatcher));
        self.service.start(link, info, listen);
    }
}

/// A port nothing holds right now.
fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn on(port: u16) -> AcceptChange {
    AcceptChange {
        enabled: Some(true),
        address: Some("127.0.0.1".to_owned()),
        port: Some(port),
        workspace_root: None,
    }
}

fn off() -> AcceptChange {
    AcceptChange {
        enabled: Some(false),
        ..AcceptChange::default()
    }
}

fn stored_on(port: u16) -> AcceptSettings {
    AcceptSettings {
        enabled: true,
        address: Some("127.0.0.1".parse().unwrap()),
        port,
        workspace_root: None,
    }
}

/// A check whose answer the test changes between calls.
#[derive(Clone, Default)]
struct Answer(Arc<Mutex<Option<&'static str>>>);

impl Answer {
    fn refuse(&self) {
        *self.0.lock() = Some(DATA_DIR_NOT_PRIVATE);
    }

    fn allow(&self) {
        *self.0.lock() = None;
    }

    fn check(&self) -> ListenCheck {
        let answer = self.clone();
        Arc::new(move || *answer.0.lock())
    }
}

async fn wait_for(f: &Fixture, want: impl Fn(&AcceptStatus) -> bool) -> AcceptStatus {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let status = f.service.status();
            if want(&status) {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the status never got there")
}

async fn connects(port: u16) -> bool {
    TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn off_by_default() {
    let f = Fixture::new(None, None);
    f.start();
    let status = f.service.status();
    assert!(!status.enabled);
    assert_eq!(status.state, AcceptState::Off);
    assert_eq!(f.service.listening(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn on_listens_and_off_closes() {
    let f = Fixture::new(None, None);
    f.start();
    let port = free_port();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(status.listening, Some(format!("127.0.0.1:{port}")));
    assert!(connects(port).await);
    assert!(settings::load(f.data.path()).0.enabled);

    let status = f.service.set(off()).await.unwrap();
    assert_eq!(status.state, AcceptState::Off);
    assert!(!connects(port).await);
    assert!(!settings::load(f.data.path()).0.enabled);
}

#[tokio::test(flavor = "multi_thread")]
async fn off_closes_even_when_the_save_fails() {
    let f = Fixture::new(None, None);
    f.start();
    let port = free_port();
    f.service.set(on(port)).await.unwrap();
    // The temp file's name taken by a directory fails every save.
    std::fs::create_dir(f.data.path().join("accept.json.tmp")).unwrap();

    let refused = f.service.set(off()).await.unwrap_err();
    assert!(refused.starts_with("save_failed: "), "{refused}");
    assert!(!connects(port).await);
    assert!(!f.service.status().enabled);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unchanged_set_keeps_the_listener() {
    let f = Fixture::new(None, None);
    f.start();
    let port = free_port();
    f.service.set(on(port)).await.unwrap();
    let mut held = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    // Let the listener take it up.
    tokio::time::sleep(Duration::from_millis(100)).await;

    f.service.set(on(port)).await.unwrap();
    // A closed listener would have dropped it: the read would end at once.
    let mut byte = [0_u8; 1];
    let read = tokio::time::timeout(
        Duration::from_millis(300),
        tokio::io::AsyncReadExt::read(&mut held, &mut byte),
    )
    .await;
    assert!(read.is_err(), "the connection ended: {read:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_taken_port_is_retried_until_it_is_free() {
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let f = Fixture::new(None, None);
    f.start();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Retrying);
    assert_eq!(status.listening, None);
    assert!(status.error.is_some());

    drop(holder);
    tokio::time::timeout(Duration::from_secs(10), async {
        while f.service.listening().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.service.status().error, None);
    f.service.shutdown().await;
    assert!(!connects(port).await);
    assert_eq!(f.service.set(on(port)).await.unwrap_err(), "shutting_down");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusing_system_ignores_the_file_and_refuses_on_but_allows_off() {
    let port = free_port();
    let f = Fixture::new(Some("data_dir_not_private"), Some(stored_on(port)));
    f.start();
    assert_eq!(f.service.status().state, AcceptState::Off);
    assert!(!connects(port).await);
    assert_eq!(
        f.service.set(on(port)).await.unwrap_err(),
        "data_dir_not_private"
    );
    let status = f.service.set(off()).await.unwrap();
    assert!(!status.enabled);
    assert_eq!(status.unsupported, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_check_is_asked_when_turning_on_not_when_the_service_is_built() {
    let answer = Answer::default();
    let f = Fixture::with_check(answer.check(), None);
    answer.refuse();
    f.start();
    let port = free_port();
    assert_eq!(
        f.service.set(on(port)).await.unwrap_err(),
        DATA_DIR_NOT_PRIVATE
    );
    let status = f.service.status();
    assert!(!status.enabled);
    assert_eq!(status.state, AcceptState::Off);
    assert_eq!(status.unsupported.as_deref(), Some(DATA_DIR_NOT_PRIVATE));
    assert_eq!(f.service.listening(), None);
    assert!(!connects(port).await);

    answer.allow();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(status.unsupported, None);
    assert!(connects(port).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_stops_for_good_once_the_check_refuses() {
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let answer = Answer::default();
    let f = Fixture::with_check(answer.check(), None);
    f.start();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Retrying);

    answer.refuse();
    let status = wait_for(&f, |s| s.state == AcceptState::Off).await;
    assert!(status.enabled);
    assert_eq!(status.unsupported.as_deref(), Some(DATA_DIR_NOT_PRIVATE));
    assert_eq!(status.error, None);

    // The port is free and the check passes again, but nothing asks for it.
    drop(holder);
    answer.allow();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(f.service.listening(), None);
    assert!(!connects(port).await);

    // The same setting again starts over.
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(status.unsupported, None);
    assert!(connects(port).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_start_command_opens_no_listener() {
    let f = Fixture::new(Some(DATA_DIR_NOT_PRIVATE), None);
    let prepared = super::net::prepare("127.0.0.1:0".parse().unwrap(), f.data.path())
        .await
        .unwrap();
    let port = prepared.addr().port();
    f.start_with(Some(prepared));
    let status = f.service.status();
    assert_eq!(status.state, AcceptState::Off);
    assert_eq!(status.listening, None);
    assert_eq!(status.error, None);
    assert!(status.set_by_start_command);
    assert_eq!(status.port, port);
    assert_eq!(status.unsupported.as_deref(), Some(DATA_DIR_NOT_PRIVATE));
    assert_eq!(f.service.listening(), None);
    assert!(!connects(port).await);
    assert_eq!(
        f.service.set(off()).await.unwrap_err(),
        "set_by_start_command"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn off_works_while_refused_and_a_passing_on_then_listens() {
    let port = free_port();
    let answer = Answer::default();
    answer.refuse();
    let f = Fixture::with_check(answer.check(), Some(stored_on(port)));
    f.start();
    wait_for(&f, |s| s.unsupported.is_some()).await;

    let status = f.service.set(off()).await.unwrap();
    assert!(!status.enabled);
    assert_eq!(status.state, AcceptState::Off);
    assert!(!settings::load(f.data.path()).0.enabled);

    answer.allow();
    let status = f.service.set(on(port)).await.unwrap();
    assert!(status.enabled);
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(status.unsupported, None);
    assert!(connects(port).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_start_command_refuses_set() {
    let f = Fixture::new(None, None);
    let prepared = super::net::prepare("127.0.0.1:0".parse().unwrap(), f.data.path())
        .await
        .unwrap();
    let port = prepared.addr().port();
    f.start_with(Some(prepared));
    let status = f.service.status();
    assert!(status.set_by_start_command);
    assert_eq!(status.unsupported, None);
    assert_eq!(status.port, port);
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(
        f.service.set(off()).await.unwrap_err(),
        "set_by_start_command"
    );
    assert!(connects(port).await);
    f.service.shutdown().await;
    assert!(!connects(port).await);
}

fn root_change(path: &std::path::Path) -> AcceptChange {
    AcceptChange {
        workspace_root: Some(path.to_string_lossy().into_owned()),
        ..AcceptChange::default()
    }
}

fn stored_root(path: &std::path::Path) -> AcceptSettings {
    AcceptSettings {
        workspace_root: Some(path.to_path_buf()),
        ..AcceptSettings::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_stored_root_is_applied_after_the_start() {
    let dir = TempDir::new().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let f = Fixture::new(None, Some(stored_root(&root)));
    f.start();
    tokio::time::timeout(Duration::from_secs(10), async {
        while f.daemon.workspaces.root().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.daemon.workspaces.root(), Some(root));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_set_in_between_beats_the_stored_root() {
    let (old, new) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let old = dunce::canonicalize(old.path()).unwrap();
    let f = Fixture::new(None, Some(stored_root(&old)));
    f.service.set(root_change(new.path())).await.unwrap();
    let new = Some(dunce::canonicalize(new.path()).unwrap());

    // The check of the stored root returns late, either way.
    f.service.apply_checked_root(Ok(old));
    f.service.apply_checked_root(Err("gone".to_owned()));
    assert_eq!(f.daemon.workspaces.root(), new);
    assert_eq!(f.service.status().workspace_root_error, None);

    // A refused root keeps the old one.
    let missing = f.data.path().join("missing");
    let refused = f.service.set(root_change(&missing)).await.unwrap_err();
    assert!(refused.starts_with("invalid_workspace_root: "), "{refused}");
    assert_eq!(f.daemon.workspaces.root(), new);
}

/// Makes `set`'s check of `held` wait. The receiver resolves once it waits;
/// the sender lets it go on.
fn hold_root_check(f: &Fixture, held: PathBuf) -> (oneshot::Receiver<()>, mpsc::Sender<()>) {
    let (entered, waiting) = oneshot::channel();
    let (release, released) = mpsc::channel();
    let gate = Mutex::new(Some((entered, released)));
    f.service.use_root_check(Arc::new(move |path: &Path| {
        if path == held {
            let taken = gate.lock().take();
            if let Some((entered, released)) = taken {
                entered.send(()).unwrap();
                released.recv().unwrap();
            }
        }
        dunce::canonicalize(path).map_err(|e| e.to_string())
    }));
    (waiting, release)
}

/// Calls `set` and leaves it running.
fn set_in_background(
    f: &Fixture,
    change: AcceptChange,
) -> JoinHandle<Result<AcceptStatus, String>> {
    let service = Arc::clone(&f.service);
    tokio::spawn(async move { service.set(change).await })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_on_does_not_reopen_after_off() {
    let dir = TempDir::new().unwrap();
    let f = Fixture::new(None, None);
    f.start();
    let (waiting, release) = hold_root_check(&f, dir.path().to_path_buf());
    let port = free_port();
    let older = set_in_background(
        &f,
        AcceptChange {
            workspace_root: root_change(dir.path()).workspace_root,
            ..on(port)
        },
    );
    waiting.await.unwrap();

    f.service.set(off()).await.unwrap();
    release.send(()).unwrap();

    assert_eq!(older.await.unwrap().unwrap_err(), "superseded");
    assert!(!f.service.status().enabled);
    assert_eq!(f.service.listening(), None);
    assert!(!connects(port).await);
    let stored = settings::load(f.data.path()).0;
    assert!(!stored.enabled);
    assert_eq!(stored.workspace_root, None);
    assert_eq!(f.daemon.workspaces.root(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_root_does_not_replace_a_newer_one() {
    let (a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let f = Fixture::new(None, None);
    let (waiting, release) = hold_root_check(&f, a.path().to_path_buf());
    let older = set_in_background(&f, root_change(a.path()));
    waiting.await.unwrap();

    f.service.set(root_change(b.path())).await.unwrap();
    release.send(()).unwrap();

    assert_eq!(older.await.unwrap().unwrap_err(), "superseded");
    let b = Some(dunce::canonicalize(b.path()).unwrap());
    assert_eq!(settings::load(f.data.path()).0.workspace_root, b);
    assert_eq!(f.daemon.workspaces.root(), b);
    let shown = b.map(|p| p.to_string_lossy().into_owned());
    assert_eq!(f.service.status().workspace_root, shown);
}
