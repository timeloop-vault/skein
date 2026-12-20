// The fakes implement async trait methods that never wait.
#![allow(clippy::unused_async_trait_impl, clippy::assert_is_empty)]

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;
use skein_client::{PairError, PairResponse};
use skein_proto::devices::format_pairing_string;

use super::keychain::{MemoryTokenStore, TokenStore};
use super::model::{HostEntry, HostList};
use super::pair_error::HostErrorCode as Code;
use super::service::{Connections, HostService, HostView, Pairer};
use super::store;
use crate::daemon_conn::{DaemonState, RefusedReason};

const SECRET: &str = "tok-secret-1";

fn key() -> String {
    "ab".repeat(32)
}

fn pairing() -> String {
    format_pairing_string("code123", &key())
}

fn answer(daemon: &str, token: &str) -> PairResponse {
    PairResponse {
        device_id: format!("dev-{daemon}"),
        token: token.to_owned(),
        daemon_id: daemon.to_owned(),
        host_name: format!("host {daemon}"),
    }
}

fn connected() -> DaemonState {
    DaemonState::Connected {
        instance_id: "i".into(),
        build: "b".into(),
        generation: 1,
    }
}

type PairCall = (String, String, Option<String>);

#[derive(Clone, Default)]
struct FakePairer {
    answers: Arc<Mutex<VecDeque<Result<PairResponse, PairError>>>>,
    /// (addr, key hash, device name) per call; the code is not recorded.
    calls: Arc<Mutex<Vec<PairCall>>>,
    /// When set, a call waits here after it has been recorded.
    block: Arc<Mutex<Option<Arc<tokio::sync::Notify>>>>,
    /// Notified (one permit) each time a call has been recorded.
    entered: Arc<tokio::sync::Notify>,
}

impl FakePairer {
    fn push(&self, r: Result<PairResponse, PairError>) {
        self.answers.lock().push_back(r);
    }

    fn calls(&self) -> usize {
        self.calls.lock().len()
    }
}

impl Pairer for FakePairer {
    async fn pair(
        &self,
        addr: &str,
        key_hash: &str,
        _code: &str,
        device_name: Option<&str>,
    ) -> Result<PairResponse, PairError> {
        self.calls.lock().push((
            addr.to_owned(),
            key_hash.to_owned(),
            device_name.map(str::to_owned),
        ));
        let block = self.block.lock().clone();
        self.entered.notify_one();
        if let Some(block) = block {
            block.notified().await;
        }
        self.answers.lock().pop_front().expect("no scripted answer")
    }
}

#[derive(Clone, Default)]
struct FakeConns {
    local: Arc<Mutex<Option<String>>>,
    /// (daemon id, token) per connect.
    connects: Arc<Mutex<Vec<(String, String)>>>,
    states: Arc<Mutex<HashMap<String, DaemonState>>>,
    retries: Arc<Mutex<Vec<String>>>,
    removes: Arc<Mutex<Vec<String>>>,
}

impl Connections for FakeConns {
    fn local_daemon_id(&self) -> Option<String> {
        self.local.lock().clone()
    }

    async fn connect(&self, entry: &HostEntry, token: &str) -> DaemonState {
        self.connects
            .lock()
            .push((entry.daemon_id.clone(), token.to_owned()));
        self.states
            .lock()
            .insert(entry.daemon_id.clone(), connected());
        connected()
    }

    async fn retry(&self, daemon_id: &str) -> bool {
        let known = self.states.lock().contains_key(daemon_id);
        if known {
            self.retries.lock().push(daemon_id.to_owned());
        }
        known
    }

    fn remove(&self, daemon_id: &str) -> bool {
        self.removes.lock().push(daemon_id.to_owned());
        self.states.lock().remove(daemon_id).is_some()
    }

    fn state(&self, daemon_id: &str) -> Option<DaemonState> {
        self.states.lock().get(daemon_id).cloned()
    }
}

type Service = HostService<FakePairer, FakeConns, MemoryTokenStore>;

struct Rig {
    svc: Arc<Service>,
    pairer: FakePairer,
    conns: FakeConns,
    tokens: Arc<MemoryTokenStore>,
    dir: tempfile::TempDir,
    changes: Arc<AtomicUsize>,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::in_dir(dir, None)
    }

    /// `hosts_dir` overrides where the service reads and writes.
    fn in_dir(dir: tempfile::TempDir, hosts_dir: Option<std::path::PathBuf>) -> Self {
        let pairer = FakePairer::default();
        let conns = FakeConns::default();
        let tokens = Arc::new(MemoryTokenStore::new());
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        let svc = Arc::new(HostService::new(
            hosts_dir.unwrap_or_else(|| dir.path().to_owned()),
            pairer.clone(),
            conns.clone(),
            Arc::clone(&tokens),
            Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        ));
        Self {
            svc,
            pairer,
            conns,
            tokens,
            dir,
            changes,
        }
    }

    async fn pair(&self, daemon: &str, token: &str) -> HostView {
        self.pairer.push(Ok(answer(daemon, token)));
        self.svc
            .pair("example.test", 7000, &pairing(), " my laptop ")
            .await
            .unwrap()
    }

    fn file(&self) -> String {
        std::fs::read_to_string(store::file_path(self.dir.path())).unwrap_or_default()
    }

    fn changes(&self) -> usize {
        self.changes.load(Ordering::SeqCst)
    }
}

fn is_no_token(view: &HostView) -> bool {
    matches!(
        view.state,
        Some(DaemonState::Refused {
            reason: RefusedReason::NoToken,
            ..
        })
    )
}

mod races;

#[tokio::test]
async fn invalid_input_never_pairs() {
    let rig = Rig::new();
    let cases = [
        ("", 7000, pairing(), Code::InvalidAddress),
        ("https://x", 7000, pairing(), Code::InvalidAddress),
        ("example.test", 0, pairing(), Code::InvalidPort),
        ("example.test", 70000, pairing(), Code::InvalidPort),
        (
            "example.test",
            7000,
            "nope".to_owned(),
            Code::InvalidPairingString,
        ),
    ];
    for (address, port, string, code) in cases {
        let e = rig.svc.pair(address, port, &string, "").await.unwrap_err();
        assert_eq!(e.code, code, "{address} {port}");
    }
    assert_eq!(rig.pairer.calls(), 0);
    assert_eq!(rig.changes(), 0);
}

#[tokio::test]
async fn an_unavailable_keychain_stops_before_the_code_is_spent() {
    let rig = Rig::new();
    rig.tokens.set_unavailable(true);
    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(e.code, Code::NoKeychain);
    assert_eq!(rig.pairer.calls(), 0);
    assert!(rig.file().is_empty());
}

#[tokio::test]
async fn a_pair_stores_the_token_only_in_the_keychain() {
    let rig = Rig::new();
    let view = rig.pair("d1", SECRET).await;
    assert_eq!(view.daemon_id, "d1");
    assert_eq!(view.name, "host d1");
    assert_eq!(view.device_id, "dev-d1");
    assert!(view.enabled);
    assert_eq!(view.state, Some(connected()));
    assert_eq!(rig.tokens.get("d1").unwrap().as_deref(), Some(SECRET));
    assert_eq!(
        rig.conns.connects.lock().as_slice(),
        [("d1".to_owned(), SECRET.to_owned())]
    );
    let file = rig.file();
    assert!(file.contains("\"d1\"") && !file.contains(SECRET));
    assert!(!file.contains("code123"));
    assert!(!format!("{view:?}").contains(SECRET));
    assert_eq!(rig.changes(), 1);
    let (addr, key_hash, name) = rig.pairer.calls.lock()[0].clone();
    assert_eq!((addr.as_str(), key_hash), ("example.test:7000", key()));
    assert_eq!(name.as_deref(), Some("my laptop"));
}

#[tokio::test]
async fn an_empty_device_name_is_none_and_an_empty_host_name_falls_back() {
    let rig = Rig::new();
    let mut a = answer("d1", SECRET);
    a.host_name = "  ".into();
    rig.pairer.push(Ok(a));
    let view = rig
        .svc
        .pair("example.test", 7000, &pairing(), "  ")
        .await
        .unwrap();
    assert_eq!(view.name, "example.test");
    assert_eq!(rig.pairer.calls.lock()[0].2, None);
}

#[tokio::test]
async fn a_pair_error_stores_nothing() {
    let rig = Rig::new();
    rig.pairer.push(Err(PairError::Refused));
    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(e.code, Code::PairingRefused);
    assert!(rig.file().is_empty());
    assert!(rig.conns.connects.lock().is_empty());
    assert_eq!(rig.changes(), 0);
}

#[tokio::test]
async fn the_local_daemon_is_refused_and_nothing_is_stored() {
    let rig = Rig::new();
    *rig.conns.local.lock() = Some("d1".into());
    rig.pairer.push(Ok(answer("d1", SECRET)));
    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(e.code, Code::IsLocal);
    assert_eq!(rig.tokens.get("d1").unwrap(), None);
    assert!(rig.file().is_empty());
    assert!(rig.conns.connects.lock().is_empty());
}

#[tokio::test]
async fn pairing_again_replaces_token_entry_and_supervisor() {
    let rig = Rig::new();
    rig.pair("d1", "tok-one").await;
    rig.pair("d1", "tok-two").await;
    assert_eq!(rig.svc.list().unwrap().len(), 1);
    assert_eq!(rig.tokens.get("d1").unwrap().as_deref(), Some("tok-two"));
    let connects = rig.conns.connects.lock().clone();
    assert_eq!(connects.len(), 2);
    assert_eq!(connects[1].1, "tok-two");
}

#[tokio::test]
async fn a_failed_save_puts_the_token_back() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir");
    let rig = Rig::in_dir(dir, Some(missing));
    rig.pairer.push(Ok(answer("d1", SECRET)));
    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(e.code, Code::StoreFailed);
    assert!(e.message.contains("skeind devices revoke"));
    assert!(!e.message.contains(SECRET));
    assert_eq!(rig.tokens.get("d1").unwrap(), None);
    assert!(rig.conns.connects.lock().is_empty());

    // A re-pair that fails to save restores the token it replaced.
    rig.tokens.set("d1", "old-token").unwrap();
    rig.pairer.push(Ok(answer("d1", SECRET)));
    rig.svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(rig.tokens.get("d1").unwrap().as_deref(), Some("old-token"));
}

#[tokio::test]
async fn disable_keeps_the_token_and_enable_reconnects_with_it() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    let view = rig.svc.set_enabled("d1", false).await.unwrap();
    assert!(!view.enabled && view.state.is_none());
    assert!(rig.conns.state("d1").is_none());
    assert!(rig.file().contains("\"enabled\": false"));
    assert_eq!(rig.tokens.get("d1").unwrap().as_deref(), Some(SECRET));

    let view = rig.svc.set_enabled("d1", true).await.unwrap();
    assert!(view.enabled);
    assert_eq!(view.state, Some(connected()));
    assert_eq!(rig.conns.connects.lock().len(), 2);
    assert_eq!(rig.conns.connects.lock()[1].1, SECRET);
    assert_eq!(rig.changes(), 3);
}

#[tokio::test]
async fn disabling_a_refused_or_mismatched_host_ends_its_supervisor() {
    let refused = DaemonState::Refused {
        reason: RefusedReason::Revoked,
        message: "m".into(),
    };
    let mismatch = DaemonState::Mismatch {
        kind: crate::daemon_conn::MismatchKind::Protocol,
        daemon: "2".into(),
        app: "1".into(),
    };
    for stuck in [refused, mismatch] {
        let rig = Rig::new();
        rig.pair("d1", SECRET).await;
        rig.conns.states.lock().insert("d1".into(), stuck);

        let view = rig.svc.set_enabled("d1", false).await.unwrap();

        assert!(!view.enabled && view.state.is_none());
        assert!(rig.conns.removes.lock().contains(&"d1".to_owned()));
        assert!(rig.conns.state("d1").is_none());
    }
}

#[tokio::test]
async fn enabling_an_already_connected_host_changes_nothing() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    rig.svc.set_enabled("d1", true).await.unwrap();
    assert_eq!(rig.conns.connects.lock().len(), 1);
    assert_eq!(rig.changes(), 1);
}

#[tokio::test]
async fn enabling_without_a_token_lists_it_as_no_token() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    rig.svc.set_enabled("d1", false).await.unwrap();
    rig.tokens.delete("d1").unwrap();
    let view = rig.svc.set_enabled("d1", true).await.unwrap();
    assert!(view.enabled && is_no_token(&view));
    assert_eq!(rig.conns.connects.lock().len(), 1);
    assert!(is_no_token(&rig.svc.list().unwrap()[0]));
    assert!(rig.file().contains("\"enabled\": true"));
}

#[tokio::test]
async fn enabling_with_an_unavailable_keychain_changes_nothing() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    rig.svc.set_enabled("d1", false).await.unwrap();
    rig.tokens.set_unavailable(true);
    let e = rig.svc.set_enabled("d1", true).await.unwrap_err();
    assert_eq!(e.code, Code::NoKeychain);
    assert!(!rig.svc.list().unwrap()[0].enabled);
    assert!(rig.file().contains("\"enabled\": false"));
}

#[tokio::test]
async fn remove_deletes_the_token_and_the_entry() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    rig.pair("d2", "tok-two").await;
    rig.svc.remove("d1").await.unwrap();
    assert_eq!(rig.tokens.get("d1").unwrap(), None);
    assert_eq!(rig.tokens.get("d2").unwrap().as_deref(), Some("tok-two"));
    assert!(rig.conns.removes.lock().contains(&"d1".to_owned()));
    let ids: Vec<_> = rig
        .svc
        .list()
        .unwrap()
        .into_iter()
        .map(|v| v.daemon_id)
        .collect();
    assert_eq!(ids, ["d2"]);
    assert_eq!(
        rig.svc.remove("d1").await.unwrap_err().code,
        Code::UnknownHost
    );
}

#[tokio::test]
async fn a_keychain_failure_on_remove_still_removes_the_host() {
    let rig = Rig::new();
    rig.pair("d1", SECRET).await;
    rig.tokens.set_unavailable(true);
    let e = rig.svc.remove("d1").await.unwrap_err();
    assert_eq!(e.code, Code::NoKeychain);
    assert!(e.message.contains("removed from the list"));
    assert!(rig.svc.list().unwrap().is_empty());
    assert!(!rig.file().contains("\"d1\""));
}

#[tokio::test]
async fn retry_paths() {
    let rig = Rig::new();
    assert_eq!(
        rig.svc.retry("zz").await.unwrap_err().code,
        Code::UnknownHost
    );

    rig.pair("d1", SECRET).await;
    rig.svc.retry("d1").await.unwrap();
    assert_eq!(rig.conns.retries.lock().as_slice(), ["d1"]);

    // No supervisor because there was no token: a token added since is used.
    rig.svc.set_enabled("d1", false).await.unwrap();
    rig.tokens.delete("d1").unwrap();
    rig.svc.set_enabled("d1", true).await.unwrap();
    rig.svc.retry("d1").await.unwrap();
    assert!(is_no_token(&rig.svc.list().unwrap()[0]));
    rig.tokens.set("d1", "tok-new").unwrap();
    rig.svc.retry("d1").await.unwrap();
    assert_eq!(rig.svc.list().unwrap()[0].state, Some(connected()));
    assert_eq!(rig.conns.connects.lock().last().unwrap().1, "tok-new");
}

fn seeded(rig: &Rig, hosts: &[(&str, bool)]) {
    let mut list = HostList::default();
    for (id, enabled) in hosts {
        list.upsert(HostEntry {
            daemon_id: (*id).to_owned(),
            name: (*id).to_owned(),
            address: "example.test".into(),
            port: 7000,
            key_hash: key(),
            device_id: format!("dev-{id}"),
            enabled: *enabled,
        });
    }
    store::save(rig.dir.path(), &list).unwrap();
}

#[tokio::test]
async fn startup_connects_only_the_enabled_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let list_rig = Rig::in_dir(dir, None);
    seeded(&list_rig, &[("on", true), ("off", false), ("bare", true)]);
    // The service reads the file at construction, so build a second one.
    let dir = list_rig.dir;
    let rig = Rig::in_dir(dir, None);
    rig.tokens.set("on", "tok-on").unwrap();
    rig.tokens.set("off", "tok-off").unwrap();
    rig.svc.start_enabled().await;
    assert_eq!(
        rig.conns.connects.lock().as_slice(),
        [("on".to_owned(), "tok-on".to_owned())]
    );
    let views = rig.svc.list().unwrap();
    assert_eq!(views[0].state, Some(connected()));
    assert!(views[1].state.is_none());
    assert!(is_no_token(&views[2]));
}

#[tokio::test]
async fn a_corrupt_file_connects_nothing_and_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(store::file_path(dir.path()), "{ not json").unwrap();
    let rig = Rig::in_dir(dir, None);
    rig.svc.start_enabled().await;
    assert!(rig.conns.connects.lock().is_empty());
    let e = rig.svc.list().unwrap_err();
    assert_eq!(e.code, Code::StoreFailed);
    assert!(e.message.contains("hosts.json"));
    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(e.code, Code::StoreFailed);
    assert_eq!(rig.pairer.calls(), 0);
    assert_eq!(
        rig.svc.remove("d1").await.unwrap_err().code,
        Code::StoreFailed
    );
    assert_eq!(rig.file(), "{ not json");
}
