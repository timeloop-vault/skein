//! A supervisor for a remote daemon: it connects and nothing else.

use super::fixture::{DAEMON_ID, Rig};
use crate::daemon_conn::DaemonState;

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_daemon_of_another_build_is_adopted_without_a_tray() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up_as("some-other-build");

    let state = rig.sup.connect_or_start().await;

    assert!(matches!(state, DaemonState::Connected { .. }), "{state:?}");
    assert_eq!(rig.tray_starts(), 0);
    assert_eq!(rig.daemon_starts(), 0);
    assert!(rig.sup.link().get().is_some());
    let event = rig.sup.state_event();
    assert_eq!(event.daemon_id.as_deref(), Some(DAEMON_ID));
    assert!(!event.is_local);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_daemon_that_is_not_running_is_never_started() {
    let rig = Rig::remote(DAEMON_ID);

    let DaemonState::Failed { message } = rig.sup.connect_or_start().await else {
        panic!("expected failed");
    };

    assert!(message.contains(DAEMON_ID), "{message}");
    assert_eq!(rig.daemon_starts(), 0);
    assert!(rig.sup.link().get().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_with_another_id_is_refused_naming_both() {
    let rig = Rig::remote("configured-id");
    rig.bring_daemon_up();

    let DaemonState::Failed { message } = rig.sup.connect_or_start().await else {
        panic!("expected failed");
    };

    assert!(message.contains("configured-id"), "{message}");
    assert!(message.contains(DAEMON_ID), "{message}");
    assert!(rig.sup.link().get().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_daemon_cannot_be_stopped_or_restarted_from_here() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    rig.sup.connect_or_start().await;
    let before = rig.sup.state();

    assert!(rig.sup.stop("test").await.is_err());
    assert!(rig.sup.require_local().is_err());
    assert_eq!(rig.sup.restart().await, before);

    assert_eq!(rig.sup.state(), before);
    assert_eq!(
        rig.process.ended.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_supervisor_learns_its_daemon_id_from_the_hello() {
    let rig = Rig::running(super::fixture::APP_BUILD);
    assert_eq!(rig.sup.daemon_id(), None);
    assert_eq!(rig.sup.state_event().daemon_id, None);

    rig.sup.connect_or_start().await;

    assert_eq!(rig.sup.daemon_id().as_deref(), Some(DAEMON_ID));
    let event = rig.sup.state_event();
    assert!(event.is_local);
    assert!(matches!(event.state, DaemonState::Connected { .. }));
}
