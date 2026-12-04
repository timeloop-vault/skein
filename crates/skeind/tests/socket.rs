//! The real `skeind` binary, started as a child process and driven over its
//! local socket with `skein-client` (#795). Every run uses a throwaway data
//! directory and a unique identifier, never a real Skein profile.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;
use skein_client::{Client, ConnectError};
use skein_daemon::db::Database;
use skein_proto::request::RoomsRequest;
use skein_proto::wire::{ClientKind, Endpoint, Hello};
use skein_proto::{Reply, Request};

/// Generous for a loaded machine running the pre-commit gate.
const READY_LIMIT: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_secs(10);

/// A child that is killed and reaped when dropped, so a failed assertion
/// cannot leak it. Only ever this one child.
struct Daemon {
    child: Child,
    started: Instant,
}

impl Daemon {
    fn start(identifier: &str, data_dir: &Path) -> Self {
        // app/src-tauri holds harness-config/, what the manual smoke run used.
        let resource_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri");
        let child = Command::new(env!("CARGO_BIN_EXE_skeind"))
            .arg("--identifier")
            .arg(identifier)
            .arg("--data-dir")
            .arg(data_dir)
            .arg("--resource-dir")
            .arg(resource_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start skeind");
        eprintln!("started skeind pid {}", child.id());
        Self {
            child,
            started: Instant::now(),
        }
    }

    /// Ends the child and returns what it wrote to stderr.
    fn stop(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let mut out = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut out);
        }
        out
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn hello() -> Hello {
    Hello::new(ClientKind::App, vec![])
}

/// Retries the connect while nothing listens yet; fails with the child's
/// stderr if it exits early or never comes up.
async fn connect_when_ready(endpoint: &Endpoint, daemon: &mut Daemon) -> Client {
    loop {
        if let Some(status) = daemon.child.try_wait().expect("try_wait") {
            let err = daemon.stop();
            panic!("skeind exited early ({status}); stderr:\n{err}");
        }
        match tokio::time::timeout(STEP, Client::connect(endpoint, hello())).await {
            Ok(Ok(client)) => {
                eprintln!("skeind ready after {:?}", daemon.started.elapsed());
                return client;
            }
            Ok(Err(ConnectError::NotRunning)) => {}
            Ok(Err(e)) => {
                let err = daemon.stop();
                panic!("connect failed: {e}; stderr:\n{err}");
            }
            Err(_) => {
                let err = daemon.stop();
                panic!("connect timed out; stderr:\n{err}");
            }
        }
        if daemon.started.elapsed() > READY_LIMIT {
            let err = daemon.stop();
            panic!("skeind not listening after {READY_LIMIT:?}; stderr:\n{err}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn load_rooms(client: &Client) -> serde_json::Value {
    let answer = tokio::time::timeout(STEP, client.request(Request::Rooms(RoomsRequest::Load)))
        .await
        .expect("rooms load timed out");
    let Ok(Reply::Json(v)) = answer else {
        panic!("rooms load: {answer:?}");
    };
    v
}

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
    assert!(stderr.contains("another skeind"), "{stderr}");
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
