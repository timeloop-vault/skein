//! The tray helper's session (#799) against the real `skeind` binary.

mod common;

use std::time::Duration;

use common::{
    Daemon, STEP, connect_when_ready, create_room, daemon_status, identifier, running_shell,
    shell_room, wait_running,
};
use skein_proto::wire::Endpoint;
use skein_tray::session::{self, Command, Update};
use tokio::sync::mpsc;

const POLL: Duration = Duration::from_millis(200);

fn harnesses(json: &serde_json::Value) -> Vec<skein_proto::RunningHarness> {
    serde_json::from_value(json.clone()).expect("running harnesses")
}

#[tokio::test]
async fn a_tray_session_sees_what_the_daemon_runs() {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("tray-status");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let plain = connect_when_ready(&endpoint, &mut daemon).await;
    create_room(&plain, shell_room(work.path())).await;
    wait_running(&plain, &running_shell()).await;

    let tray = session::connect(&endpoint).await.expect("tray connect");
    let (tx, rx) = mpsc::unbounded_channel();
    let (updates_tx, mut updates) = mpsc::unbounded_channel();
    let task = tokio::spawn(session::run(tray, POLL, rx, move |u| {
        let _ = updates_tx.send(u);
    }));

    let first = tokio::time::timeout(STEP, updates.recv())
        .await
        .expect("no update in time")
        .expect("session ended");
    let expected = harnesses(&daemon_status(&plain).await["running"]);
    assert_eq!(expected.len(), 1);
    assert_eq!(first, Update::Status(expected));
    let accept = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
    assert!(
        matches!(accept, Some(Update::Accept(Some(_)))),
        "{accept:?}"
    );

    drop(tx);
    // Polls already queued come first.
    loop {
        let update = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
        match update.expect("session ended without Closed") {
            Update::Closed => break,
            Update::Status(_) | Update::Accept(_) => {}
            other @ (Update::Notice(_) | Update::Notify(_)) => panic!("{other:?}"),
        }
    }
    tokio::time::timeout(STEP, task).await.unwrap().unwrap();
    assert_eq!(updates.recv().await, None, "an update after Closed");
    common::stop_cleanly(&plain, &mut daemon).await;
}

#[tokio::test]
async fn a_tray_stop_ends_the_daemon_and_the_session() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("tray-stop");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let plain = connect_when_ready(&endpoint, &mut daemon).await;
    assert_eq!(
        daemon_status(&plain).await["running"],
        serde_json::json!([])
    );

    let tray = session::connect(&endpoint).await.expect("tray connect");
    let (tx, rx) = mpsc::unbounded_channel();
    let (updates_tx, mut updates) = mpsc::unbounded_channel();
    let task = tokio::spawn(session::run(tray, Duration::from_secs(60), rx, move |u| {
        let _ = updates_tx.send(u);
    }));

    let first = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
    assert_eq!(first, Some(Update::Status(Vec::new())));
    let accept = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
    assert!(
        matches!(accept, Some(Update::Accept(Some(_)))),
        "{accept:?}"
    );
    tx.send(Command::Stop).unwrap();
    let stopped = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
    assert_eq!(stopped, Some(Update::Status(Vec::new())));
    let closed = tokio::time::timeout(STEP, updates.recv()).await.unwrap();
    assert_eq!(closed, Some(Update::Closed));
    tokio::time::timeout(STEP, task).await.unwrap().unwrap();

    let status = daemon.wait_exit(common::EXIT_LIMIT).await;
    assert!(status.success(), "exit status {status}");
}
