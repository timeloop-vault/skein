//! Helpers the skeind integration tests share: start the real binary on a
//! throwaway data dir, connect when it listens, ask it for rooms.

#![allow(dead_code)] // each test binary uses a different subset

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use skein_client::{Client, ConnectError};
use skein_proto::request::{DaemonRequest, RoomsRequest};
use skein_proto::room_commands::RoomCommand;
use skein_proto::wire::{ClientKind, Endpoint, Hello};
use skein_proto::{Reply, Request};

/// Generous for a loaded machine running the pre-commit gate.
pub const READY_LIMIT: Duration = Duration::from_secs(30);
pub const STEP: Duration = Duration::from_secs(10);

/// A child that is killed and reaped when dropped, so a failed assertion
/// cannot leak it. Only ever this one child.
pub struct Daemon {
    pub child: Child,
    pub started: Instant,
}

impl Daemon {
    pub fn start(identifier: &str, data_dir: &Path) -> Self {
        Self::start_with(identifier, data_dir, &[])
    }

    /// [`Self::start`] with extra arguments, such as `--listen`.
    pub fn start_with(identifier: &str, data_dir: &Path, extra: &[&str]) -> Self {
        Self::start_without_env(identifier, data_dir, extra, &[])
    }

    /// [`Self::start_with`] with `unset` removed from the child's environment.
    pub fn start_without_env(
        identifier: &str,
        data_dir: &Path,
        extra: &[&str],
        unset: &[&str],
    ) -> Self {
        // app/src-tauri holds harness-config/, what the manual smoke run used.
        let resource_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri");
        let mut command = Command::new(env!("CARGO_BIN_EXE_skeind"));
        for name in unset {
            command.env_remove(name);
        }
        let child = command
            .arg("--identifier")
            .arg(identifier)
            .arg("--data-dir")
            .arg(data_dir)
            .arg("--resource-dir")
            .arg(resource_dir)
            .arg("--log-dir")
            .arg(data_dir.join("logs"))
            .args(extra)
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
    pub fn stop(&mut self) -> String {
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

pub fn hello() -> Hello {
    Hello::new(ClientKind::App, vec![])
}

/// Retries the connect while nothing listens yet; fails with the child's
/// stderr if it exits early or never comes up.
pub async fn connect_when_ready(endpoint: &Endpoint, daemon: &mut Daemon) -> Client {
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

impl Daemon {
    /// Waits for the child to exit by itself; fails the test when it does not.
    pub async fn wait_exit(&mut self, limit: Duration) -> ExitStatus {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "skeind did not exit in {limit:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// What the (already exited) child wrote to stderr.
    pub fn stderr_text(&mut self) -> String {
        let mut out = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut out);
        }
        out
    }
}

/// An identifier unique to this test run and test.
pub fn identifier(test: &str) -> String {
    format!(
        "com.timeloop-vault.skein.test798b.{}.{test}",
        std::process::id()
    )
}

/// How long a clean stop may take, generous for a loaded machine.
pub const EXIT_LIMIT: Duration = Duration::from_secs(30);

/// The marker file the shell harness writes its own pid to, in its cwd.
pub const PID_FILE: &str = "shell.pid";

/// A room `r1` with one running stand-in shell harness `h1` that records its
/// own pid in [`PID_FILE`] (in `work`) and then sleeps. The sleep is bounded so
/// a harness leaked by a failed test ends by itself.
pub fn shell_room(work: &Path) -> serde_json::Value {
    #[cfg(windows)]
    let cmd = vec![
        "powershell",
        "-NoProfile",
        "-Command",
        "$PID | Set-Content shell.pid; Start-Sleep 120",
    ];
    #[cfg(not(windows))]
    let cmd = vec!["sh", "-c", "echo $$ > shell.pid; exec sleep 120"];
    serde_json::json!({
        "id": "r1", "name": "Lifecycle", "task": "", "status": "idle", "badge": 0,
        "activeHarnessId": "h1", "cwd": work.to_string_lossy(),
        "harnesses": [{
            "id": "h1", "kind": "byoh", "name": "Shell", "status": "idle",
            "model": "", "tokens": "0", "cmd": cmd,
        }],
    })
}

/// What `Status` lists for [`shell_room`]'s harness.
pub fn running_shell() -> serde_json::Value {
    serde_json::json!([{
        "harnessId": "h1",
        "roomId": "r1",
        "roomName": "Lifecycle",
        "harnessName": "Shell",
        "kind": "byoh",
    }])
}

async fn json_request(client: &Client, request: Request) -> serde_json::Value {
    let answer = tokio::time::timeout(STEP, client.request(request))
        .await
        .expect("request timed out");
    let Ok(Reply::Json(v)) = answer else {
        panic!("request failed: {answer:?}");
    };
    v
}

/// Loads the rooms (the store refuses writes before that) and creates `room`.
pub async fn create_room(client: &Client, room: serde_json::Value) {
    let room_id = room["id"].clone();
    load_rooms(client).await;
    let command: RoomCommand =
        serde_json::from_value(serde_json::json!({"type": "createRoom", "room": room}))
            .expect("room command");
    let executed = execute(client, command).await;
    assert_eq!(executed["refused"], serde_json::json!([]));
    // The daemon starts a room's harnesses on a rooms load after the room
    // exists, so a client that created the first room reloads, as the app
    // does.
    assert_eq!(load_rooms(client).await["rooms"][0]["id"], room_id);
}

pub async fn execute(client: &Client, command: RoomCommand) -> serde_json::Value {
    json_request(
        client,
        Request::Rooms(RoomsRequest::Execute {
            client_id: "lifecycle-test".to_owned(),
            commands: vec![command],
        }),
    )
    .await
}

/// Sets a stored room's `task` with a `PatchRoom` at the revision the daemon
/// reports now. `task` is not part of the structural key, so the store only
/// writes it after its debounce.
pub async fn patch_task(client: &Client, room_id: &str, task: &str) {
    let loaded = load_rooms(client).await;
    let revision = loaded["rooms"]
        .as_array()
        .and_then(|rooms| rooms.iter().find(|r| r["id"] == room_id))
        .map(|r| r["revision"].clone())
        .expect("the room is stored");
    let command: RoomCommand = serde_json::from_value(serde_json::json!({
        "type": "patchRoom",
        "roomId": room_id,
        "expectedRevision": revision,
        "fields": {"task": task},
    }))
    .expect("room command");
    let executed = execute(client, command).await;
    assert_eq!(executed["refused"], serde_json::json!([]));
}

pub async fn daemon_status(client: &Client) -> serde_json::Value {
    json_request(client, Request::Daemon(DaemonRequest::Status)).await
}

/// Polls `Status` until `running` equals `want`; panics with the last answer.
pub async fn wait_running(client: &Client, want: &serde_json::Value) -> serde_json::Value {
    let deadline = Instant::now() + READY_LIMIT;
    loop {
        let status = daemon_status(client).await;
        if &status["running"] == want {
            return status;
        }
        assert!(Instant::now() < deadline, "never reached {want}: {status}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The pid the shell harness wrote to its marker, once it is complete.
pub async fn shell_pid(work: &Path) -> u32 {
    let deadline = Instant::now() + READY_LIMIT;
    loop {
        if let Ok(text) = std::fs::read_to_string(work.join(PID_FILE))
            && text.ends_with('\n')
            && let Ok(pid) = text.trim().parse()
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "the shell never wrote its pid");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&out.stdout).contains(&format!(" {pid} "))
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Waits for the process to be gone.
pub async fn wait_gone(pid: u32) {
    let deadline = Instant::now() + STEP;
    while process_alive(pid) {
        assert!(Instant::now() < deadline, "process {pid} is still alive");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Asks the daemon to stop and waits for it to exit; returns its answer.
pub async fn stop_cleanly(client: &Client, daemon: &mut Daemon) -> serde_json::Value {
    let answer = json_request(client, Request::Daemon(DaemonRequest::Stop)).await;
    let status = daemon.wait_exit(EXIT_LIMIT).await;
    assert!(status.success(), "exit status {status}");
    answer
}

pub async fn load_rooms(client: &Client) -> serde_json::Value {
    let answer = tokio::time::timeout(STEP, client.request(Request::Rooms(RoomsRequest::Load)))
        .await
        .expect("rooms load timed out");
    let Ok(Reply::Json(v)) = answer else {
        panic!("rooms load: {answer:?}");
    };
    v
}
