//! One connection at a time, whoever asks and whenever a close arrives.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use skein_daemon::transport::DaemonLink;
use skein_proto::Reply;

use super::fixture::{APP_BUILD, Rig};
use crate::daemon_conn::DaemonState;
use crate::socket_test_support::read_request;

fn generation(state: &DaemonState) -> u64 {
    match state {
        DaemonState::Connected { generation, .. } => *generation,
        other => panic!("not connected: {other:?}"),
    }
}

fn connected_count(rig: &Rig) -> usize {
    rig.recorded()
        .iter()
        .filter(|s| matches!(s, DaemonState::Connected { .. }))
        .count()
}

/// The fake daemon ends once told to stop, like skeind.
fn die_when_stopped(rig: &Rig) {
    let stops = rig.slot.lock().as_ref().unwrap().stops.clone();
    let slot = rig.slot.clone();
    tokio::spawn(async move {
        while stops.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if let Some(mut d) = slot.lock().take() {
            d.kill();
        }
    });
}

async fn pongs(rig: &Rig) -> bool {
    rig.link.request(read_request(), None).await == Ok(Reply::Json(json!("pong")))
}

#[tokio::test(flavor = "multi_thread")]
async fn two_concurrent_starts_from_failed_make_one_connection() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.set_state(&DaemonState::Failed {
        message: "x".to_owned(),
    });
    // `start` answers the in-flight state to a second caller; the connect
    // path itself (boot, restart) must also hand the waiter the result.
    let (a, b) = tokio::join!(rig.sup.start(), rig.sup.start());
    assert!(matches!(
        b,
        DaemonState::Connecting | DaemonState::Connected { .. }
    ));
    let (c, d) = tokio::join!(rig.sup.connect_or_start(), rig.sup.connect_or_start());
    assert_eq!(generation(&a), 1, "{a:?}");
    assert_eq!(c, a);
    assert_eq!(d, a);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.served.load(Ordering::SeqCst), 1, "one app client");
    assert_eq!(rig.tray_starts(), 1);
    assert_eq!(connected_count(&rig), 1);
    assert!(pongs(&rig).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn start_during_the_reconnect_backoff_connects_once_and_ends_the_loop() {
    let rig = Rig::running_unstartable(Duration::from_millis(100), vec![600]);
    assert_eq!(generation(&rig.sup.connect_or_start().await), 1);
    rig.kill_daemon();
    rig.wait_state("failed, in the backoff", |s| {
        matches!(s, DaemonState::Failed { .. })
    })
    .await;
    rig.bring_daemon_up();

    let state = rig.sup.start().await;
    assert_eq!(generation(&state), 2, "{state:?}");
    // Past the end of the backoff the loop must not touch the connection.
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(rig.sup.state(), state);
    assert_eq!(rig.recorded().last(), Some(&state));
    assert_eq!(rig.served.load(Ordering::SeqCst), 2);
    assert!(pongs(&rig).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_close_leaves_the_current_connection_alone() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    die_when_stopped(&rig);
    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 2, "{state:?}");

    rig.sup.on_closed(1).await;
    rig.sup.on_closed(99).await;
    assert_eq!(rig.sup.state(), state);
    assert!(rig.link.get().is_some());
    assert!(rig.sup.0.client.lock().is_some());
    assert!(pongs(&rig).await);
    assert_eq!(rig.recorded().last(), Some(&state));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_dying_while_the_connection_is_adopted_still_reconnects() {
    let rig = Rig::running(APP_BUILD);
    rig.kill_daemon_during_next_adopt();
    // The close lands before `connected` is stored.
    let first = rig.sup.connect_or_start().await;
    assert_eq!(generation(&first), 1, "{first:?}");
    rig.wait_state("generation 2", |s| {
        matches!(s, DaemonState::Connected { generation: 2, .. })
    })
    .await;
    assert_eq!(rig.daemon_starts(), 1);
    assert!(pongs(&rig).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_connected_never_passes_through_stopped() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    die_when_stopped(&rig);
    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 2, "{state:?}");
    let recorded = rig.recorded();
    assert!(
        recorded
            .iter()
            .all(|s| !matches!(s, DaemonState::Stopped { .. })),
        "{recorded:?}"
    );
    assert_eq!(
        recorded
            .iter()
            .filter(|s| **s == DaemonState::Reconnecting)
            .count(),
        1,
        "{recorded:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_works_when_the_daemon_closes_without_answering_stop() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    rig.slot
        .lock()
        .as_ref()
        .unwrap()
        .hang_stop
        .store(true, Ordering::SeqCst);
    die_when_stopped(&rig);
    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 2, "{state:?}");
    assert!(
        rig.recorded()
            .iter()
            .all(|s| !matches!(s, DaemonState::Stopped { .. })),
        "{:?}",
        rig.recorded()
    );
    assert!(pongs(&rig).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_client_ends_its_call_task() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    assert_eq!(rig.served.load(Ordering::SeqCst), 1);
    assert_eq!(rig.served_ended.load(Ordering::SeqCst), 0);
    // Drop every handle on the live connection, the daemon staying up.
    rig.link.set(None);
    *rig.sup.0.client.lock() = None;
    let ended = rig.served_ended.clone();
    crate::socket_test_support::wait_until("the call task ends", move || {
        ended.load(Ordering::SeqCst) == 1
    })
    .await;
}
