//! The connection log lines name the daemon (#1029).
//!
//! The capture is one global subscriber for the whole test binary (a scoped
//! one would miss the supervisor's tasks on other threads), so other tests
//! log into it too: each test here reads only the lines of a daemon id that
//! no other test uses.

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use skein_client::ConnectError;

use super::fixture::Rig;
use super::stopping::announce_as;
use crate::daemon_conn::DaemonState;
use crate::socket_test_support::wait_until;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn install() -> Self {
        static CAPTURE: OnceLock<Captured> = OnceLock::new();
        let captured = CAPTURE.get_or_init(|| {
            let captured = Captured::default();
            let writer = captured.clone();
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .try_init()
                .expect("no other test installs a subscriber");
            captured
        });
        captured.clone()
    }

    /// The lines about the daemon `id`.
    fn lines(&self, id: &str) -> Vec<String> {
        let field = format!("daemon={id} ");
        String::from_utf8_lossy(&self.0.lock())
            .lines()
            .filter(|line| line.contains(&field))
            .map(str::to_owned)
            .collect()
    }

    /// Waits for a line about `id` that contains `text`.
    async fn wait_line(&self, id: &str, text: &str) {
        let (this, id, wanted) = (self.clone(), id.to_owned(), text.to_owned());
        wait_until(text, move || {
            this.lines(&id).iter().any(|line| line.contains(&wanted))
        })
        .await;
    }
}

/// Fails the first `failures` connects; returns the attempt counter.
fn fail_first(rig: &Rig, failures: usize) -> Arc<AtomicUsize> {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&attempts);
    *rig.sup.0.fault.lock() = Some(Arc::new(move || {
        (counter.fetch_add(1, Ordering::SeqCst) < failures).then_some(ConnectError::Timeout)
    }));
    // A callsite first hit by another test while the subscriber was being
    // installed could have been cached as disabled.
    tracing::callsite::rebuild_interest_cache();
    attempts
}

#[tokio::test(flavor = "multi_thread")]
async fn the_lost_and_success_lines_name_the_daemon_and_count_the_attempts() {
    const ID: &str = "log-lost-host";
    let log = Captured::install();
    let rig = Rig::remote(ID);
    rig.bring_daemon_up_named(ID);
    rig.sup.connect_remote().await;
    let attempts = fail_first(&rig, 2);
    announce_as(&rig, 1, "stop request\nWARN forged").await;

    rig.kill_daemon();
    log.wait_line(ID, "reconnecting to the daemon failed").await;
    rig.bring_daemon_up_named(ID);
    log.wait_line(ID, "connected to the daemon daemon=").await;

    let total = attempts.load(Ordering::SeqCst);
    assert!(total >= 3, "{total}");
    let lines = log.lines(ID);
    let lost = "the daemon announced its stop and the connection ended; reconnecting";
    assert!(
        lines.iter().any(|l| l.contains(lost)
            && l.ends_with(&format!(
                r#"daemon={ID} local=false reason="stop request\nWARN forged""#
            ))),
        "{lines:#?}"
    );
    let success = format!("connected to the daemon daemon={ID} local=false attempts={total}");
    assert!(lines.iter().any(|l| l.ends_with(&success)), "{lines:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_callers_failed_attempt_is_counted() {
    const ID: &str = "log-first-host";
    let log = Captured::install();
    let rig = Rig::remote(ID);
    rig.bring_daemon_up_named(ID);
    fail_first(&rig, 1);

    rig.sup.connect_remote().await;
    rig.wait_state("connected", |s| matches!(s, DaemonState::Connected { .. }))
        .await;

    log.wait_line(ID, "local=false attempts=2").await;
}

/// A connected remote is lost and its reconnect is answered with `error`.
async fn gives_up_once(id: &str, error: fn() -> ConnectError, state: &str) {
    const GAVE_UP: &str = "the daemon cannot be used; not retrying";
    let log = Captured::install();
    let rig = Rig::remote(id);
    rig.bring_daemon_up_named(id);
    rig.sup.connect_remote().await;
    *rig.sup.0.fault.lock() = Some(Arc::new(move || Some(error())));
    tracing::callsite::rebuild_interest_cache();

    rig.kill_daemon();
    log.wait_line(id, GAVE_UP).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let lines = log.lines(id);
    let gave_up: Vec<_> = lines.iter().filter(|l| l.contains(GAVE_UP)).collect();
    assert_eq!(gave_up.len(), 1, "{lines:#?}");
    let fields = format!("daemon={id} local=false state={state}");
    assert!(gave_up[0].contains(&fields), "{lines:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_that_finds_a_protocol_mismatch_says_it_gives_up() {
    let mismatch = || ConnectError::VersionMismatch {
        client: 1,
        daemon: 2,
        message: String::new(),
    };
    gives_up_once("log-mismatch-host", mismatch, "Mismatch").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_that_is_refused_says_it_gives_up() {
    let refusal = || ConnectError::Unauthorized;
    gives_up_once("log-refused-host", refusal, "Refused").await;
}
