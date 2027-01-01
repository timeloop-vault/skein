//! What the status says while a wanted listener is not open, and who counts
//! as a connected app (#1210). A child of `tests.rs`, whose fixture it shares.

use skein_proto::wire::ClientKind;

use super::refusal::Seen;
use super::*;
use crate::client_router::tests::support::{FakeLocal, FakePeer, router};

fn assert_never_off(seen: &Seen) {
    let statuses = seen.statuses();
    assert_ne!(statuses.len(), 0);
    for status in statuses {
        assert_ne!(status.state, AcceptState::Off, "{status:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebind_never_shows_off() {
    let f = Fixture::new(None, None);
    f.start();
    let old = free_port();
    f.service.set(on(old)).await.unwrap();
    let seen = Seen::from(&f);
    let new = free_port();
    let status = f.service.set(on(new)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);

    assert_never_off(&seen);
    let first = seen.statuses().remove(0);
    assert_eq!(first.state, AcceptState::Retrying);
    assert_eq!(first.listening, None);
    assert_eq!(first.error, None);
    assert!(!connects(old).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_with_the_setting_on_never_shows_off() {
    let port = free_port();
    let f = Fixture::new(None, Some(stored_on(port)));
    let seen = Seen::from(&f);
    f.start();
    assert_ne!(f.service.status().state, AcceptState::Off);
    wait_for(&f, |s| s.state == AcceptState::Listening).await;
    assert_never_off(&seen);

    f.service.set(off()).await.unwrap();
    let last = seen.statuses().pop().unwrap();
    assert_eq!(last.state, AcceptState::Off);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_app_on_this_machine_is_reported_connected() {
    let f = Fixture::new(None, None);
    // The test daemon's own client always counts as attached.
    let clients = router(&FakeLocal::new(false));
    let service = AcceptService::new(AcceptDeps {
        data_dir: f.data.path().to_path_buf(),
        workspaces: f.daemon.workspaces.clone(),
        devices: f.daemon.devices.clone(),
        events: Arc::clone(&f.daemon.event_seq),
        clients: Arc::clone(&clients),
        refusal: Arc::new(|| None),
        retry_every: Duration::from_millis(20),
    });
    let add = |local| {
        let sender = Arc::new(FakePeer::default());
        clients.add_peer(ClientKind::App, local, Vec::new(), sender)
    };
    let _remote = add(false);
    assert!(!service.status().app_connected);
    let app = add(true);
    assert!(service.status().app_connected);
    drop(app);
    assert!(!service.status().app_connected);
}
