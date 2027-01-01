//! Turning the setting on and off, and what a paired device sees of it.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use skein_client::ConnectError;
use skein_proto::accept::{AcceptState, DEVICE_PAIRED_EVENT};
use skein_proto::devices::DeviceList;
use skein_proto::request::{AcceptRequest, DevicesRequest, WorkspacesRequest};
use skein_proto::{Replay, Request};

use crate::common::{
    READY_LIMIT, STEP, create_room, process_alive, running_shell, shell_pid, shell_room,
    stop_cleanly, wait_running,
};
use crate::support::{
    Host, connects, free_port, paired_device, ping, request, status, stderr, stdout, wait_listening,
};

#[tokio::test]
async fn on_and_off_while_running_keep_pairings_and_harnesses() {
    let mut host = Host::new("accept_onoff");
    let work = tempfile::TempDir::new().unwrap();
    let (client, mut daemon) = host.start_with(&[]).await;
    create_room(&client, shell_room(work.path())).await;
    let pid = shell_pid(work.path()).await;
    wait_running(&client, &running_shell()).await;

    assert!(!status(&client).await.enabled);
    assert_eq!(status(&client).await.state, AcceptState::Off);
    let refused = host.cli(&["pair"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(stdout(&refused), "");
    assert!(
        stderr(&refused).contains("skeind accept on"),
        "{}",
        stderr(&refused)
    );

    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let on = host.accept_on(port);
    assert!(on.contains(&format!("on, listening on {addr}")), "{on}");
    let device = paired_device(&host, &addr, "phone").await;
    let remote = device.connect().await.expect("connect");
    assert_eq!(remote.instance_id(), client.instance_id(), "no restart");
    ping(&remote).await;
    assert_eq!(status(&client).await.connected_devices, 1);
    wait_running(&client, &running_shell()).await;
    assert!(process_alive(pid));

    let off = host.cli_ok(&["accept", "off"]);
    assert!(off.contains("disconnected: phone"), "{off}");
    tokio::time::timeout(STEP, remote.closed())
        .await
        .expect("the remote connection stayed open");
    let again = device.connect().await;
    assert!(
        matches!(again, Err(ConnectError::Io(_))),
        "{:?}",
        again.err()
    );
    let listed = request(&client, Request::Devices(DevicesRequest::List))
        .await
        .expect("devices.list");
    let listed: DeviceList = serde_json::from_value(listed).unwrap();
    assert_eq!(listed.devices.len(), 1);
    assert_eq!(listed.devices[0].id, device.id);
    assert_eq!(listed.devices[0].revoked_ms, None);
    assert!(process_alive(pid));
    wait_running(&client, &running_shell()).await;

    host.accept_on(port);
    let remote = device.connect().await.expect("the same token again");
    ping(&remote).await;
    assert_eq!(remote.instance_id(), client.instance_id(), "no restart");
    assert!(process_alive(pid));
    assert_eq!(shell_pid(work.path()).await, pid, "not started again");
    wait_running(&client, &running_shell()).await;
    assert!(daemon.child.try_wait().unwrap().is_none());

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn the_setting_and_the_pairing_survive_a_restart() {
    let mut host = Host::new("accept_restart");
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    host.accept_on(port);
    let device = paired_device(&host, &addr, "phone").await;
    let first_instance = client.instance_id().to_owned();
    stop_cleanly(&client, &mut daemon).await;
    assert!(!connects(&addr).await);

    let (client, mut daemon) = host.start_with(&[]).await;
    let now = wait_listening(&client).await;
    assert!(now.enabled);
    assert_eq!(now.listening.as_deref(), Some(addr.as_str()));
    let remote = device.connect().await.expect("connect after a restart");
    assert_ne!(remote.instance_id(), first_instance);
    ping(&remote).await;

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn a_paired_device_may_neither_read_nor_change_the_setting() {
    let mut host = Host::new("accept_remote");
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port();
    host.accept_on(port);
    let device = paired_device(&host, &format!("127.0.0.1:{port}"), "phone").await;
    let remote = device.connect().await.expect("connect");
    let before = status(&client).await;

    let set = |enabled, port| {
        Request::Accept(AcceptRequest::Set {
            enabled,
            address: None,
            port,
            workspace_root: None,
        })
    };
    for asked in [
        Request::Accept(AcceptRequest::Status),
        set(Some(false), None),
        set(None, Some(free_port())),
    ] {
        assert_eq!(request(&remote, asked).await, Err("local_only".to_owned()));
    }
    assert_eq!(status(&client).await, before);
    ping(&remote).await;

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn a_changed_port_refuses_the_old_and_serves_the_new() {
    let mut host = Host::new("accept_port");
    let (client, mut daemon) = host.start_with(&[]).await;
    let old = free_port();
    let old_addr = format!("127.0.0.1:{old}");
    host.accept_on(old);
    let device = paired_device(&host, &old_addr, "phone").await;
    let remote = device.connect().await.expect("connect");

    let mut new = free_port();
    while new == old {
        new = free_port();
    }
    let new_addr = format!("127.0.0.1:{new}");
    host.cli_ok(&["accept", "on", "--port", &new.to_string()]);
    tokio::time::timeout(STEP, remote.closed())
        .await
        .expect("the old listener's connection stayed open");
    assert!(!connects(&old_addr).await);
    assert!(device.connect().await.is_err());
    let moved = device.at(&new_addr).connect().await.expect("the new port");
    ping(&moved).await;
    assert_eq!(status(&client).await.listening, Some(new_addr));

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn a_workspace_root_set_by_the_cli_reaches_a_paired_device() {
    let mut host = Host::new("accept_root");
    let first = tempfile::TempDir::new().unwrap();
    let second = tempfile::TempDir::new().unwrap();
    let canonical = |d: &tempfile::TempDir| {
        let path = std::fs::canonicalize(d.path()).unwrap();
        let path = path.to_str().unwrap();
        // The daemon reports a Windows path without the verbatim prefix.
        json!(path.strip_prefix(r"\\?\").unwrap_or(path))
    };
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    host.accept_on(port);
    let device = paired_device(&host, &addr, "phone").await;
    let remote = device.connect().await.expect("connect");
    let list = || Request::Workspaces(WorkspacesRequest::List);
    let root = |v: Result<Value, String>| v.expect("workspaces.list")["root"].clone();
    assert_eq!(root(request(&remote, list()).await), Value::Null);

    for dir in [&first, &second] {
        let path = dir.path().to_str().unwrap();
        host.cli_ok(&["accept", "on", "--workspace-root", path]);
        // Over the connection made before the change: the listener stays.
        assert_eq!(root(request(&remote, list()).await), canonical(dir));
    }
    stop_cleanly(&client, &mut daemon).await;

    let (client, mut daemon) = host.start_with(&[]).await;
    wait_listening(&client).await;
    let remote = device.connect().await.expect("connect after a restart");
    // The stored root is checked beside the start.
    let deadline = Instant::now() + READY_LIMIT;
    while root(request(&remote, list()).await) == Value::Null {
        assert!(Instant::now() < deadline, "no workspace root");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(root(request(&remote, list()).await), canonical(&second));

    host.cli_ok(&["accept", "on", "--no-workspace-root"]);
    assert_eq!(root(request(&remote, list()).await), Value::Null);

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn device_paired_tells_a_local_subscriber_the_id_and_name_only() {
    let mut host = Host::new("accept_event");
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port();
    host.accept_on(port);
    let (replay, mut events) =
        tokio::time::timeout(STEP, client.subscribe(client.instance_id(), 0))
            .await
            .expect("subscribe timed out")
            .expect("subscribe");
    assert!(matches!(replay, Replay::Events { .. }), "{replay:?}");

    let device = paired_device(&host, &format!("127.0.0.1:{port}"), "phone").await;
    let event = tokio::time::timeout(READY_LIMIT, async {
        loop {
            let event = events.recv().await.expect("the subscription ended");
            if event.event == DEVICE_PAIRED_EVENT {
                return event;
            }
        }
    })
    .await
    .expect("no device-paired event");
    let payload: Value = serde_json::from_str(&event.payload).unwrap();
    // `seq` is what the event sink stamps on every event.
    assert_eq!(
        payload,
        json!({"deviceId": device.id, "name": "phone", "seq": event.seq})
    );

    stop_cleanly(&client, &mut daemon).await;
}
