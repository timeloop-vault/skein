//! The real `skeind` binary's lifecycle (#798): status, a stop request, the
//! exit flush and a daemon that serves with no client attached.

mod common;

use std::time::Duration;

use common::{
    Daemon, STEP, apply, connect_when_ready, create_room, daemon_status, hello, identifier,
    load_rooms, process_alive, running_shell, shell_pid, shell_room, stop_cleanly, wait_gone,
    wait_running,
};
use serde_json::json;
use skein_client::Client;
use skein_proto::room_mutations::RoomMutation;
use skein_proto::wire::Endpoint;

#[tokio::test]
async fn status_of_a_daemon_with_nothing_running() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("status");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    let status = daemon_status(&client).await;
    assert_eq!(status["running"], json!([]));
    assert_eq!(status["pid"], json!(daemon.child.id()));
    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn a_stop_request_ends_the_daemon_and_its_harness() {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("stop");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    create_room(&client, shell_room(work.path())).await;
    wait_running(&client, &running_shell()).await;
    let shell = shell_pid(work.path()).await;
    assert!(process_alive(shell), "the shell is not running");

    let pid_file = data.path().join("skeind.pid");
    let held = std::fs::read_to_string(&pid_file).expect("no skeind.pid while running");
    assert_eq!(held.trim(), daemon.child.id().to_string());

    let closed = client.closed();
    let answer = stop_cleanly(&client, &mut daemon).await;
    assert!(!pid_file.exists(), "skeind.pid left behind after the stop");
    assert_eq!(answer["running"], running_shell());
    assert_eq!(answer["pid"], json!(daemon.child.id()));

    tokio::time::timeout(STEP, closed)
        .await
        .expect("the connection stayed open after the stop");
    wait_gone(shell).await;
    let again = Client::connect(&endpoint, hello()).await;
    assert!(again.is_err(), "a stopped daemon still accepts connections");
}

/// #908: the app spawns skeind with stderr piped and quits, so the read end
/// closes. A log line used to panic on that, before the stop took effect.
#[tokio::test]
async fn stop_completes_after_stderr_reader_is_gone() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("stderrgone");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    drop(daemon.child.stderr.take());

    let closed = client.closed();
    let answer = stop_cleanly(&client, &mut daemon).await;
    assert_eq!(answer["pid"], json!(daemon.child.id()));
    assert!(
        !data.path().join("skeind.pid").exists(),
        "skeind.pid left behind after the stop"
    );
    tokio::time::timeout(STEP, closed)
        .await
        .expect("the connection stayed open after the stop");
}

/// Changes a room's `task`, which is not part of the structural key, so the
/// store only writes it after its debounce.
async fn change_task(client: &Client, work: &std::path::Path) {
    let mut room = shell_room(work);
    room["task"] = json!("changed just before the stop");
    let update: RoomMutation =
        serde_json::from_value(json!({"type": "updateRoom", "room": room})).unwrap();
    let applied = apply(client, update).await;
    assert_eq!(applied["skipped"], json!([]));
}

#[tokio::test]
async fn pending_room_writes_are_flushed_by_a_stop() {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("flush");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut first = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;
    create_room(&client, shell_room(work.path())).await;
    wait_running(&client, &running_shell()).await;

    change_task(&client, work.path()).await;
    stop_cleanly(&client, &mut first).await;

    let mut second = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut second).await;
    let rooms = load_rooms(&client).await;
    assert_eq!(rooms["rooms"][0]["task"], "changed just before the stop");
    stop_cleanly(&client, &mut second).await;
}

#[tokio::test]
async fn a_restarted_daemon_runs_its_harnesses_with_no_client() {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("noclient");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut first = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;
    create_room(&client, shell_room(work.path())).await;
    wait_running(&client, &running_shell()).await;
    let first_shell = shell_pid(work.path()).await;
    stop_cleanly(&client, &mut first).await;
    wait_gone(first_shell).await;
    std::fs::remove_file(work.path().join(common::PID_FILE)).unwrap();

    // No client for the first seconds: the daemon starts the harness itself.
    let mut second = Daemon::start(&id, data.path());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(second.child.try_wait().unwrap().is_none(), "exited early");
    let client = connect_when_ready(&endpoint, &mut second).await;
    wait_running(&client, &running_shell()).await;
    let shell = shell_pid(work.path()).await;
    assert_ne!(shell, first_shell);

    // A new client finds the same harness, the same process.
    drop(client);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let client = Client::connect(&endpoint, hello()).await.unwrap();
    let status = daemon_status(&client).await;
    assert_eq!(status["running"], running_shell());
    assert_eq!(shell_pid(work.path()).await, shell);
    assert!(process_alive(shell));

    stop_cleanly(&client, &mut second).await;
    wait_gone(shell).await;
}

#[tokio::test]
async fn a_stop_request_announces_the_stop_before_the_connection_closes() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("announce");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    // An unknown instance answers a gap and registers the live subscription.
    let (_replay, mut events) = tokio::time::timeout(STEP, client.subscribe("", 0))
        .await
        .expect("subscribe timed out")
        .expect("subscribe failed");

    stop_cleanly(&client, &mut daemon).await;

    let mut stopping = None;
    while let Some(event) = tokio::time::timeout(STEP, events.recv())
        .await
        .expect("the connection stayed open after the stop")
    {
        if event.event == "skein://daemon-stopping" {
            stopping = Some(event);
        }
    }
    let event = stopping.expect("no skein://daemon-stopping before the connection closed");
    let payload: serde_json::Value = serde_json::from_str(&event.payload).unwrap();
    assert_eq!(payload["reason"], json!("stop request"));
}
