//! The accept setting (#1208) against a real skeind: turned on and off with
//! the `skeind accept` CLI, reached by a paired device over the remote
//! endpoint.

mod common;
#[path = "accept/support.rs"]
mod support;

#[path = "accept/dialed.rs"]
mod dialed;
#[path = "accept/setting.rs"]
mod setting;
#[cfg(windows)]
#[path = "accept/windows.rs"]
mod windows;

use common::stop_cleanly;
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
