//! The real `skeind` binary, started as a child process and driven over its
//! local socket with `skein-client` (#795). Every run uses a throwaway data
//! directory and a unique identifier, never a real Skein profile.

mod common;

use std::time::{Duration, Instant};

use common::{Daemon, READY_LIMIT, STEP, connect_when_ready, hello, load_rooms};
use serde_json::json;
use skein_client::Client;
use skein_daemon::db::Database;
use skein_proto::Request;
use skein_proto::request::RoomsRequest;
use skein_proto::wire::Endpoint;

#[tokio::test]
async fn the_binary_serves_the_socket_and_refuses_a_second_daemon() {
    let data = tempfile::TempDir::new().unwrap();
    let identifier = format!("com.timeloop-vault.skein.test795.{}", std::process::id());
    let endpoint = Endpoint::for_profile(&identifier, data.path());

    let mut first = Daemon::start(&identifier, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;

    assert_eq!(client.build(), env!("CARGO_PKG_VERSION"));
    assert_ne!(client.instance_id(), "");
    assert_eq!(load_rooms(&client).await["rooms"], json!([]));

    // A second client at the same time sees the same daemon.
    let other = Client::connect(&endpoint, hello()).await.unwrap();
    assert_eq!(other.instance_id(), client.instance_id());
    assert_eq!(load_rooms(&other).await["rooms"], json!([]));

    // A live agent token, minted behind the first daemon's back. Building a
    // daemon revokes every live token, so a second skeind that got as far as
    // `Daemon::build` before being refused would revoke this one.
    let db = Database::open(&data.path().join("skein.db")).unwrap();
    db.ensure_room_token("room-under-test", 1).unwrap();
    assert_eq!(db.rooms_with_live_tokens().unwrap(), ["room-under-test"]);

    // A second skeind on the same profile is refused and the first lives on.
    let mut second = Daemon::start(&identifier, data.path());
    let deadline = Instant::now() + READY_LIMIT;
    let status = loop {
        if let Some(s) = second.child.try_wait().unwrap() {
            break s;
        }
        assert!(Instant::now() < deadline, "the second skeind kept running");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let stderr = second.stop();
    assert!(!status.success(), "second skeind exited ok: {stderr}");
    assert!(stderr.contains("already running"), "{stderr}");
    assert_eq!(load_rooms(&client).await["rooms"], json!([]));
    assert_eq!(
        db.rooms_with_live_tokens().unwrap(),
        ["room-under-test"],
        "the refused second skeind revoked the first daemon's tokens"
    );

    // Killing the daemon ends both connections and fails a new request.
    let closed = client.closed();
    let other_closed = other.closed();
    let _ = first.stop();
    tokio::time::timeout(STEP, closed)
        .await
        .expect("client.closed() did not complete");
    tokio::time::timeout(STEP, other_closed)
        .await
        .expect("second client.closed() did not complete");
    let after = tokio::time::timeout(STEP, client.request(Request::Rooms(RoomsRequest::Load)))
        .await
        .expect("request after kill hung");
    assert!(after.is_err(), "{after:?}");
}
