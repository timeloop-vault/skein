//! A daemon killed hard leaves its lock file behind; the next daemon on the
//! same data dir must start and serve (#798). A lock still held by a process
//! that serves nothing is waited for (#1090).

mod common;

use std::time::Duration;

use common::{Daemon, connect_when_ready, hello, load_rooms};
use serde_json::json;
use skein_client::{Client, ConnectError};
use skein_daemon::instance_lock;
use skein_proto::wire::Endpoint;

#[tokio::test]
async fn a_daemon_killed_hard_does_not_block_the_next_one() {
    let data = tempfile::TempDir::new().unwrap();
    let identifier = format!("com.timeloop-vault.skein.test798.{}", std::process::id());
    let endpoint = Endpoint::for_profile(&identifier, data.path());

    let mut first = Daemon::start(&identifier, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;
    assert_eq!(load_rooms(&client).await["rooms"], json!([]));
    let first_id = client.instance_id().to_owned();
    // Through the child handle: no clean shutdown, the lock file stays.
    let _ = first.stop();
    assert!(data.path().join("skeind.lock").is_file());

    let mut second = Daemon::start(&identifier, data.path());
    let again = connect_when_ready(&endpoint, &mut second).await;
    assert_ne!(
        again.instance_id(),
        first_id,
        "a new daemon, not the old one"
    );
    assert_eq!(load_rooms(&again).await["rooms"], json!([]));
    let _ = Client::connect(&endpoint, hello()).await.unwrap();
    let _ = second.stop();
}

/// The test process stands in for a daemon that is still stopping: it holds
/// the lock and serves nothing.
#[tokio::test]
async fn a_held_lock_with_nobody_serving_is_waited_for() {
    let data = tempfile::TempDir::new().unwrap();
    let identifier = format!("com.timeloop-vault.skein.test1090.{}", std::process::id());
    let endpoint = Endpoint::for_profile(&identifier, data.path());

    let held = instance_lock::acquire(data.path()).unwrap();
    let mut daemon = Daemon::start(&identifier, data.path());
    tokio::time::sleep(Duration::from_secs(3)).await;
    if let Some(status) = daemon.child.try_wait().expect("try_wait") {
        let err = daemon.stop();
        panic!("skeind did not wait ({status}); stderr:\n{err}");
    }
    let early = Client::connect(&endpoint, hello()).await;
    assert!(
        matches!(early, Err(ConnectError::NotRunning)),
        "served without the lock"
    );

    drop(held);
    let client = connect_when_ready(&endpoint, &mut daemon).await;
    assert_eq!(load_rooms(&client).await["rooms"], json!([]));
    // It reached the lock while it was held, not only after the drop.
    let err = daemon.stop();
    assert!(
        err.contains("waited for the previous daemon to release the data dir lock"),
        "{err}"
    );
}
