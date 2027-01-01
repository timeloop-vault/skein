//! Windows: a data folder other accounts can reach keeps the daemon from
//! listening (#1209).

use std::path::Path;
use std::process::Command;

use skein_proto::Request;
use skein_proto::accept::AcceptState;
use skein_proto::request::AcceptRequest;

use crate::common::stop_cleanly;
use crate::support::{Host, connects, free_port, request, status, stderr, wait_listening};

const REFUSED: &str = "data_dir_not_private";

/// Changes the access list of a test's own folder; false when `icacls` cannot
/// be started.
fn icacls(dir: &Path, change: &[&str]) -> bool {
    match Command::new("icacls").arg(dir).args(change).output() {
        Ok(out) => {
            assert!(
                out.status.success(),
                "icacls {change:?}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            true
        }
        Err(e) => {
            eprintln!("skipped: icacls cannot be started: {e}");
            false
        }
    }
}

/// Lets Everyone (by SID, whatever the display language) read `dir`.
fn open_to_everyone(dir: &Path) -> bool {
    icacls(dir, &["/grant", "*S-1-1-0:(R)"])
}

fn on(port: u16) -> Request {
    Request::Accept(AcceptRequest::Set {
        enabled: Some(true),
        address: Some("127.0.0.1".to_owned()),
        port: Some(port),
        workspace_root: None,
    })
}

#[tokio::test]
async fn turning_on_is_refused_while_everyone_may_read_the_data_folder() {
    let mut host = Host::new("accept_open_folder");
    if !open_to_everyone(host.path()) {
        return;
    }
    let (client, mut daemon) = host.start_with(&[]).await;
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");

    assert_eq!(request(&client, on(port)).await, Err(REFUSED.to_owned()));
    let now = status(&client).await;
    assert!(!now.enabled, "{now:?}");
    assert_eq!(now.state, AcceptState::Off);
    assert_eq!(now.unsupported.as_deref(), Some(REFUSED));
    assert!(!connects(&addr).await);

    // Fixing the folder needs no restart.
    assert!(icacls(host.path(), &["/remove", "*S-1-1-0"]));
    request(&client, on(port)).await.expect("accept.set");
    let now = wait_listening(&client).await;
    assert_eq!(now.listening.as_deref(), Some(addr.as_str()));
    assert_eq!(now.unsupported, None);
    assert!(connects(&addr).await);

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn with_listen_an_open_data_folder_leaves_only_the_local_socket() {
    let mut host = Host::new("accept_open_listen");
    if !open_to_everyone(host.path()) {
        return;
    }
    let addr = format!("127.0.0.1:{}", free_port());
    let (client, mut daemon) = host.start_with(&["--listen", &addr]).await;

    let now = status(&client).await;
    assert_eq!(now.state, AcceptState::Off);
    assert_eq!(now.listening, None);
    assert!(now.set_by_start_command, "{now:?}");
    assert_eq!(now.unsupported.as_deref(), Some(REFUSED));
    assert!(!connects(&addr).await);
    assert!(daemon.child.try_wait().unwrap().is_none());
    // No TLS identity is made in a folder others can read.
    assert!(!host.path().join("tls").exists());
    // `accept on` cannot help here, so `pair` must not suggest it.
    let pair = host.cli(&["pair"]);
    assert!(!pair.status.success(), "{}", stderr(&pair));
    assert!(
        stderr(&pair).contains("restart skeind"),
        "{}",
        stderr(&pair)
    );
    assert!(!stderr(&pair).contains("accept on"), "{}", stderr(&pair));

    stop_cleanly(&client, &mut daemon).await;
}
