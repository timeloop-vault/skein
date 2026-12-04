//! What the real `skeind` binary logs across its lifecycle, and how it stops
//! on SIGTERM (#798).

mod common;

use std::path::Path;

use common::{
    Daemon, READY_LIMIT, connect_when_ready, create_room, identifier, running_shell, shell_room,
    stop_cleanly, wait_running,
};
use skein_proto::wire::Endpoint;

/// Every `skeind.log.*` file in the log dir, concatenated.
fn read_log(data: &Path) -> String {
    let mut out = String::new();
    for entry in std::fs::read_dir(data.join("logs")).expect("log dir") {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("skeind.log.") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
    out
}

#[tokio::test]
async fn the_log_records_start_and_stop_and_a_refused_daemon_adds_nothing() {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("log");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut first = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;
    create_room(&client, shell_room(work.path())).await;
    wait_running(&client, &running_shell()).await;

    // A second skeind on the same data dir is refused, loudly on stderr.
    let mut second = Daemon::start(&id, data.path());
    let second_pid = second.child.id();
    let status = second.wait_exit(READY_LIMIT).await;
    let stderr = second.stderr_text();
    assert!(!status.success(), "second skeind exited ok: {stderr}");
    assert!(stderr.contains("already running"), "{stderr}");

    stop_cleanly(&client, &mut first).await;

    let log = read_log(data.path());
    assert_eq!(log.matches("skeind starting").count(), 1, "{log}");
    assert!(log.contains(&format!("pid={}", first.child.id())), "{log}");
    assert!(log.contains("skeind stopping"), "{log}");
    assert!(log.contains("stop request"), "{log}");
    assert!(log.contains("stopped_harnesses=1"), "{log}");
    assert!(
        !log.contains(&format!("pid={second_pid}")),
        "the refused daemon wrote to the log: {log}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn sigterm_stops_the_daemon_and_flushes_pending_rooms() {
    use serde_json::json;
    use skein_proto::room_mutations::RoomMutation;

    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let id = identifier("sigterm");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut first = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut first).await;
    create_room(&client, shell_room(work.path())).await;
    wait_running(&client, &running_shell()).await;
    let shell = common::shell_pid(work.path()).await;

    let mut room = shell_room(work.path());
    room["task"] = json!("changed just before SIGTERM");
    let update: RoomMutation =
        serde_json::from_value(json!({"type": "updateRoom", "room": room})).unwrap();
    common::apply(&client, update).await;

    let killed = std::process::Command::new("kill")
        .args(["-TERM", &first.child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = first.wait_exit(common::EXIT_LIMIT).await;
    assert!(status.success(), "exit status {status}");
    common::wait_gone(shell).await;
    assert!(read_log(data.path()).contains("SIGTERM"));

    let mut second = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut second).await;
    let rooms = common::load_rooms(&client).await;
    assert_eq!(rooms["rooms"][0]["task"], "changed just before SIGTERM");
    stop_cleanly(&client, &mut second).await;
}
