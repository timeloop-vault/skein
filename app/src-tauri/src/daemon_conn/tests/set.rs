//! `DaemonSet`: which supervisor a daemon id names.

use super::fixture::{APP_BUILD, DAEMON_ID, Rig};
use crate::daemon_conn::DaemonSet;

#[tokio::test(flavor = "multi_thread")]
async fn no_daemon_is_the_local_one_and_an_unknown_id_is_refused() {
    let local = Rig::new();
    let set = DaemonSet::new(local.sup.clone());

    assert!(set.resolve(None).is_ok());
    assert!(set.local().daemon_id().is_none());
    assert_eq!(
        set.resolve(Some("nobody")).err().as_deref(),
        Some("unknown daemon nobody")
    );
    assert!(set.link(Some("nobody")).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_daemon_is_found_by_the_id_it_answered_with() {
    let local = Rig::running(APP_BUILD);
    let set = DaemonSet::new(local.sup.clone());
    assert!(set.resolve(Some(DAEMON_ID)).is_err(), "not heard from yet");

    local.sup.connect_or_start().await;

    let found = set.resolve(Some(DAEMON_ID)).unwrap();
    assert!(found.state_event().is_local);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_is_found_by_its_configured_id_and_listed_after_the_local_one() {
    let local = Rig::new();
    let remote = Rig::remote("remote-1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("remote-1".to_owned(), remote.sup.clone());

    let found = set.resolve(Some("remote-1")).unwrap();
    assert!(!found.state_event().is_local);
    assert!(set.link(Some("remote-1")).is_ok());
    let listed: Vec<_> = set
        .list()
        .into_iter()
        .map(|e| (e.daemon_id, e.is_local))
        .collect();
    assert_eq!(
        listed,
        vec![(None, true), (Some("remote-1".to_owned()), false)]
    );
}
