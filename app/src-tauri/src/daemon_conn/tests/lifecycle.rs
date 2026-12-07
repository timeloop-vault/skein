//! `stop`, `status` and `start`.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::fixture::{APP_BUILD, Rig};
use crate::daemon_conn::DaemonState;

#[tokio::test(flavor = "multi_thread")]
async fn status_reads_the_daemons_pid() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    let status = rig.sup.status().await.unwrap();
    assert_eq!(status.pid, 4242);
    assert_eq!(status.running.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn status_and_stop_error_when_not_connected_and_keep_the_state() {
    let rig = Rig::new();
    assert!(rig.sup.status().await.is_err());
    let before = rig.sup.state();
    assert!(rig.sup.stop("test").await.is_err());
    assert_eq!(rig.sup.state(), before);
    assert_eq!(rig.recorded().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_marks_stopped_waits_for_the_daemon_and_never_reconnects() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
    let stops = rig.slot.lock().as_ref().unwrap().stops.clone();

    // The fake daemon ends once it has been told to stop, like skeind.
    let killer = {
        let slot = rig.slot.clone();
        tokio::spawn(async move {
            while stops.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if let Some(mut d) = slot.lock().take() {
                d.kill();
            }
        })
    };
    let status = rig.sup.stop("update install").await.unwrap();
    killer.await.unwrap();

    assert_eq!(status.pid, 4242);
    assert_eq!(
        rig.sup.state(),
        DaemonState::Stopped {
            reason: "update install".to_owned()
        }
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.sup.state().is_stopped());
    assert_eq!(rig.daemon_starts(), 0, "no reconnect attempt after a stop");
    assert!(rig.link.get().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn start_after_a_stop_connects_again_with_the_next_generation() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;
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
    rig.sup.stop("quit").await.unwrap();

    let state = rig.sup.start().await;
    assert!(
        matches!(state, DaemonState::Connected { generation: 2, .. }),
        "{state:?}"
    );
    assert_eq!(rig.daemon_starts(), 1);
    // Connected already: start is a no-op.
    assert_eq!(rig.sup.start().await, state);
    assert_eq!(rig.daemon_starts(), 1);
}
