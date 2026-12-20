//! A supervisor for a remote daemon: it connects and nothing else.

use std::sync::atomic::Ordering;

use serde_json::json;

use super::fixture::{APP_BUILD, DAEMON_ID, Rig};
use crate::daemon_conn::{DaemonSet, DaemonState, RefusedReason};
use crate::socket_calls::app_hello;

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

    let DaemonState::Refused { reason, message } = rig.sup.connect_or_start().await else {
        panic!("expected refused");
    };

    assert_eq!(reason, crate::daemon_conn::RefusedReason::WrongDaemon);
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

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_daemon_asks_a_client_with_no_capability_and_reaches_no_seam() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    rig.sup.connect_or_start().await;

    let answer = rig
        .daemon_ask("files.dirty", &json!({ "roomId": "r" }))
        .await;

    assert!(answer.unwrap().is_err(), "no client may answer a remote");
    assert_eq!(rig.served.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_daemons_call_is_refused_even_when_the_hello_claimed_the_capability() {
    let rig = Rig::remote(DAEMON_ID);
    *rig.sup.0.hello_override.lock() = Some(app_hello());
    rig.bring_daemon_up();
    rig.sup.connect_or_start().await;

    let answer = rig
        .daemon_ask("files.dirty", &json!({ "roomId": "r" }))
        .await;

    let message = answer.unwrap().unwrap_err();
    assert!(message.contains("does not answer"), "{message}");
    assert_eq!(rig.served.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_daemons_calls_are_still_served() {
    let rig = Rig::running(APP_BUILD);
    rig.sup.connect_or_start().await;

    assert_eq!(rig.served.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_that_is_the_local_daemon_is_refused_at_connect() {
    let local = Rig::running(APP_BUILD);
    let set = DaemonSet::new(local.sup.clone());
    local.sup.connect_or_start().await;
    let remote = Rig::remote(DAEMON_ID);
    remote.bring_daemon_up();
    set.add_remote(DAEMON_ID.to_owned(), remote.sup.clone());

    let DaemonState::Refused { reason, message } = remote.sup.connect_or_start().await else {
        panic!("expected refused");
    };

    assert_eq!(reason, RefusedReason::WrongDaemon);
    assert!(message.contains("own"), "{message}");
    assert!(remote.sup.link().get().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_connected_before_the_local_id_was_known_is_refused_when_it_is() {
    let local = Rig::new();
    let set = DaemonSet::new(local.sup.clone());
    let remote = Rig::remote("same-id");
    remote.bring_daemon_up_named("same-id");
    set.add_remote("same-id".to_owned(), remote.sup.clone());
    assert!(matches!(
        remote.sup.connect_or_start().await,
        DaemonState::Connected { .. }
    ));
    local.bring_daemon_up_named("same-id");

    local.sup.connect_or_start().await;

    let state = remote.sup.state();
    assert!(
        matches!(
            state,
            DaemonState::Refused {
                reason: RefusedReason::WrongDaemon,
                ..
            }
        ),
        "{state:?}"
    );
    assert!(remote.sup.link().get().is_none());
    assert!(set.remote("same-id").is_some());
}
