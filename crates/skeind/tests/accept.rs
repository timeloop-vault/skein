//! The accept setting (#1208) against a real skeind: turned on and off with
//! the `skeind accept` CLI, reached by a paired device over the remote
//! endpoint. Windows refuses to turn it on, so only the tests that need no
//! setting run there.

mod common;
#[path = "accept/support.rs"]
mod support;

#[cfg(not(windows))]
#[path = "accept/dialed.rs"]
mod dialed;
#[cfg(not(windows))]
#[path = "accept/setting.rs"]
mod setting;

use common::stop_cleanly;
#[cfg(windows)]
use support::free_port;
use support::{Host, connects, paired_device, stderr, stdout};

#[tokio::test]
async fn with_listen_the_start_command_decides_and_off_is_refused() {
    let mut host = Host::new("accept_listen");
    let (client, mut daemon) = host.start_with(&["--listen", "127.0.0.1:0"]).await;

    let status = support::status(&client).await;
    assert!(status.set_by_start_command, "{status:?}");
    let listening = status.listening.clone().expect("listening");
    let shown = host.cli(&["accept", "status"]);
    assert!(shown.status.success(), "{}", stderr(&shown));
    assert!(
        stdout(&shown).contains("set by the start command (--listen)"),
        "{}",
        stdout(&shown)
    );
    let device = paired_device(&host, &listening, "phone").await;
    let remote = device.connect().await.expect("connect");

    let off = host.cli(&["accept", "off"]);
    assert_eq!(off.status.code(), Some(1));
    assert!(stderr(&off).contains("start command"), "{}", stderr(&off));
    assert_eq!(support::status(&client).await, {
        let mut want = status.clone();
        want.connected_devices = 1;
        want
    });
    support::ping(&remote).await;
    assert!(connects(&listening).await);
    device.connect().await.expect("a new connection");

    stop_cleanly(&client, &mut daemon).await;
}

#[cfg(windows)]
#[tokio::test]
async fn on_windows_on_is_refused_and_off_works() {
    let mut host = Host::new("accept_windows");
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port().to_string();

    let on = host.cli(&["accept", "on", "--address", "127.0.0.1", "--port", &port]);
    assert_eq!(on.status.code(), Some(1));
    assert!(
        stderr(&on).contains("accepting connections is not supported on Windows yet"),
        "{}",
        stderr(&on)
    );
    assert!(!support::status(&client).await.enabled);
    assert!(!connects(&format!("127.0.0.1:{port}")).await);

    let off = host.cli(&["accept", "off"]);
    assert!(off.status.success(), "{}", stderr(&off));
    assert!(stdout(&off).contains("connections are off"));

    stop_cleanly(&client, &mut daemon).await;
}
