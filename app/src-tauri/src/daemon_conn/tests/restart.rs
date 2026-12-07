//! `restart` from every state, and `status` in a build mismatch.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::fixture::{APP_BUILD, Rig};
use crate::daemon_conn::DaemonState;
use crate::daemon_conn::restart::CANNOT_STOP;
use crate::daemon_conn::state::MismatchKind;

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

fn generation(state: &DaemonState) -> u64 {
    match state {
        DaemonState::Connected { generation, .. } => *generation,
        other => panic!("not connected: {other:?}"),
    }
}

fn protocol_mismatch() -> DaemonState {
    DaemonState::Mismatch {
        kind: MismatchKind::Protocol,
        daemon: "9".to_owned(),
        app: "4".to_owned(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_connected_replaces_the_daemon_with_the_next_generation() {
    let rig = Rig::running(APP_BUILD);
    let first = rig.sup.connect_or_start().await;
    die_when_stopped(&rig);

    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), generation(&first) + 1, "{state:?}");
    assert_eq!(rig.daemon_starts(), 1);
    assert!(rig.link.get().is_some());
    // Never taken for a crash: nothing but the restart reconnected.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.daemon_starts(), 1);
    assert_eq!(rig.sup.state(), state);
    assert!(rig.recorded().contains(&DaemonState::Reconnecting));
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_a_build_mismatch_stops_the_old_daemon_over_an_extra_client() {
    let rig = Rig::running("old-build");
    let mismatch = rig.sup.connect_or_start().await;
    assert!(matches!(
        mismatch,
        DaemonState::Mismatch {
            kind: MismatchKind::Build,
            ..
        }
    ));
    assert!(rig.link.get().is_none());
    let stops = rig.slot.lock().as_ref().unwrap().stops.clone();
    die_when_stopped(&rig);

    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 1, "{state:?}");
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    assert_eq!(rig.daemon_starts(), 1);
    assert_eq!(rig.process.ended.load(Ordering::SeqCst), 0, "no pid kill");
}

#[tokio::test(flavor = "multi_thread")]
async fn status_in_a_build_mismatch_answers_through_an_extra_client() {
    let rig = Rig::running("old-build");
    rig.sup.connect_or_start().await;
    let status = rig.sup.status().await.unwrap();
    assert_eq!(status.pid, 4242);
    assert!(rig.link.get().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn status_in_a_protocol_mismatch_stays_an_error() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.set_state(&protocol_mismatch());
    assert!(rig.sup.status().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_a_protocol_mismatch_ends_a_verified_process_then_connects() {
    let rig = Rig::running("old-build");
    rig.sup.set_state(&protocol_mismatch());

    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 1, "{state:?}");
    assert_eq!(rig.process.ended.load(Ordering::SeqCst), 1);
    assert_eq!(rig.daemon_starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_a_protocol_mismatch_ends_nothing_when_it_cannot_verify() {
    let rig = Rig::running("old-build");
    rig.process.verified.store(false, Ordering::SeqCst);
    rig.sup.set_state(&protocol_mismatch());

    let state = rig.sup.restart().await;
    assert_eq!(
        state,
        DaemonState::Failed {
            message: CANNOT_STOP.to_owned()
        }
    );
    assert_eq!(rig.process.ended.load(Ordering::SeqCst), 0);
    assert_eq!(rig.daemon_starts(), 0);
    assert!(rig.slot.lock().is_some(), "the daemon was left alone");
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_from_failed_is_a_plain_start() {
    let rig = Rig::new();
    rig.sup.set_state(&DaemonState::Failed {
        message: "x".to_owned(),
    });
    let state = rig.sup.restart().await;
    assert_eq!(generation(&state), 1, "{state:?}");
    assert_eq!(rig.daemon_starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_restarts_act_once() {
    let rig = Rig::running("old-build");
    rig.sup.connect_or_start().await;
    let stops = rig.slot.lock().as_ref().unwrap().stops.clone();
    die_when_stopped(&rig);

    let (a, b) = tokio::join!(rig.sup.restart(), rig.sup.restart());
    assert_eq!(generation(&a), 1, "{a:?}");
    assert!(!matches!(b, DaemonState::Connected { .. }), "{b:?}");
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    assert_eq!(rig.daemon_starts(), 1);
}
