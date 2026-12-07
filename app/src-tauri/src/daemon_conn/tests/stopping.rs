//! A daemon that announces its stop is stopped, not crashed.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::fixture::{APP_BUILD, Rig};
use crate::daemon_conn::DaemonState;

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
