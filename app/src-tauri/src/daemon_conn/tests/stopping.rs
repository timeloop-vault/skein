//! A local daemon that announces its stop is stopped, not crashed. A remote
//! one is reconnected like a lost link (#1028).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use skein_client::{CloseReason, ConnectError};

use super::fixture::{APP_BUILD, DAEMON_ID, Rig};
use crate::daemon_conn::{DaemonSet, DaemonState, RefusedReason};
use crate::socket_test_support::wait_until;

const TEXT: &str = "The Skein daemon was stopped (stop request).";

/// The fake daemon announces, then ends, once told to stop.
fn announce_when_stopped(rig: &Rig) {
    let stops = rig.slot.lock().as_ref().unwrap().stops.clone();
    let slot = rig.slot.clone();
    tokio::spawn(async move {
        while stops.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if let Some(d) = slot.lock().as_ref() {
            d.announce_stopping("stop request");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Some(mut d) = slot.lock().take() {
            d.kill();
        }
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn an_announced_stop_is_stopped_with_the_reason_and_never_reconnects() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    rig.announce_and_kill_daemon("stop request").await;

    rig.wait_state("stopped", DaemonState::is_stopped).await;
    assert_eq!(
        rig.sup.state(),
        DaemonState::Stopped {
            reason: TEXT.to_owned()
        }
    );
    rig.wait_state("link cleared", |_| rig.link.get().is_none())
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.sup.state().is_stopped());
    assert_eq!(rig.daemon_starts(), 0, "no daemon started");
    assert!(!rig.recorded().contains(&DaemonState::Reconnecting));
}

#[tokio::test(flavor = "multi_thread")]
async fn start_after_an_announced_stop_connects_with_the_next_generation() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    rig.announce_and_kill_daemon("SIGTERM").await;
    rig.wait_state("stopped", DaemonState::is_stopped).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let state = rig.sup.start().await;
    assert!(
        matches!(state, DaemonState::Connected { generation: 2, .. }),
        "{state:?}"
    );
    assert_eq!(rig.daemon_starts(), 1);
    // The old connection's late close must not touch the new one.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.sup.state(), state);
    assert!(rig.link.get().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_apps_own_stop_keeps_its_reason_when_the_daemon_announces_too() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    announce_when_stopped(&rig);

    rig.sup.stop("update").await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        rig.sup.state(),
        DaemonState::Stopped {
            reason: "update".to_owned()
        }
    );
    assert_eq!(rig.daemon_starts(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_still_ends_connected_when_the_old_daemon_announces() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    announce_when_stopped(&rig);

    let state = rig.sup.restart().await;
    assert!(
        matches!(state, DaemonState::Connected { generation: 2, .. }),
        "{state:?}"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.sup.state(), state);
    assert_eq!(rig.daemon_starts(), 1);
    assert!(rig.link.get().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_close_without_an_announcement_still_reconnects() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    rig.kill_daemon();

    rig.wait_state("reconnected", |s| {
        matches!(s, DaemonState::Connected { generation: 2, .. })
    })
    .await;
    assert_eq!(rig.daemon_starts(), 1);
}

/// The fake daemon announces its stop; returns once `rig` has recorded it for
/// `generation`, so the close that follows is certainly an announced one.
pub(super) async fn announce(rig: &Rig, generation: u64) {
    announce_as(rig, generation, "stop request").await;
}

/// [`announce`] with the daemon's reason given.
pub(super) async fn announce_as(rig: &Rig, generation: u64, reason: &str) {
    rig.slot
        .lock()
        .as_ref()
        .expect("a daemon is running")
        .announce_stopping(reason);
    let sup = rig.sup.clone();
    wait_until("announcement recorded", move || {
        sup.announced(generation).is_some()
    })
    .await;
}

/// Counts the connect attempts from here on and lets them through.
fn count_attempts(rig: &Rig) -> Arc<AtomicUsize> {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&attempts);
    *rig.sup.0.fault.lock() = Some(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        None::<ConnectError>
    }));
    attempts
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_announced_stop_reconnects_like_a_lost_link() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    rig.sup.connect_remote().await;
    let attempts = count_attempts(&rig);

    announce(&rig, 1).await;
    assert!(
        matches!(
            rig.sup.state(),
            DaemonState::Connected { generation: 1, .. }
        ),
        "connected until the close: {:?}",
        rig.sup.state()
    );
    rig.kill_daemon();
    // Several failed attempts while the daemon is away.
    let seen = Arc::clone(&attempts);
    wait_until("still retrying", move || seen.load(Ordering::SeqCst) >= 5).await;
    rig.bring_daemon_up();
    rig.wait_state("reconnected", |s| {
        matches!(s, DaemonState::Connected { generation: 2, .. })
    })
    .await;

    let states = rig.recorded();
    assert!(states.contains(&DaemonState::Reconnecting));
    assert!(!states.iter().any(DaemonState::is_stopped), "{states:?}");
    assert_eq!(rig.daemon_starts(), 0, "no daemon started");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_close_reason_wins_over_an_announced_stop() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    rig.sup.connect_remote().await;
    let attempts = count_attempts(&rig);
    announce(&rig, 1).await;

    rig.sup.on_closed_with(1, Some(CloseReason::Revoked)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert!(
        matches!(
            rig.sup.state(),
            DaemonState::Refused {
                reason: RefusedReason::Revoked,
                ..
            }
        ),
        "{:?}",
        rig.sup.state()
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 0, "no reconnect attempt");
    assert!(rig.sup.link().get().is_none());
    assert!(!rig.recorded().contains(&DaemonState::Reconnecting));
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_host_after_an_announced_stop_ends_its_retries() {
    let local = Rig::new();
    let rig = Rig::remote("r1");
    rig.bring_daemon_up_named("r1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("r1".to_owned(), rig.sup.clone());
    rig.sup.connect_remote().await;
    let attempts = count_attempts(&rig);
    announce(&rig, 1).await;
    rig.kill_daemon();
    let seen = Arc::clone(&attempts);
    wait_until("retrying", move || seen.load(Ordering::SeqCst) >= 2).await;

    assert!(set.remove_remote("r1"));
    let at_removal = attempts.load(Ordering::SeqCst);
    let events = rig.recorded().len();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert!(attempts.load(Ordering::SeqCst) <= at_removal + 1);
    assert_eq!(rig.recorded().len(), events);
    assert!(rig.sup.state().is_stopped());
}
