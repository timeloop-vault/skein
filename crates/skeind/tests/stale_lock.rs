//! A daemon killed hard leaves its lock file behind; the next daemon on the
//! same data dir must start and serve (#798).

mod common;

use common::{Daemon, connect_when_ready, hello, load_rooms};
use serde_json::json;
use skein_client::Client;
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
