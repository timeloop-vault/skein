//! A kill stuck in console teardown must not block the other PTYs (#839).
//! Closing a `ConPTY` can block, and `kill` used to do it under the manager
//! lock. A fake master whose `Drop` blocks stands in for that.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use portable_pty::{MasterPty, PtySize};

use super::{PtyManager, SpawnRequest};
use crate::harness_kind::HarnessKind;
use crate::spawn_settings::SpawnSettings;

#[cfg(windows)]
const SHELL: &str = "cmd.exe";
#[cfg(not(windows))]
const SHELL: &str = "sh";

/// Bounds only a failing run, so a bug can never hang the suite.
const LONG: Duration = Duration::from_secs(10);

/// Closing it signals `entered`, then waits for `release`.
struct BlockingMaster {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

impl Drop for BlockingMaster {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        let _ = self.release.recv_timeout(LONG * 3);
    }
}

// Nothing but `drop` is ever called on it.
impl MasterPty for BlockingMaster {
    fn resize(&self, _: PtySize) -> Result<(), anyhow::Error> {
        unimplemented!()
    }
    fn get_size(&self) -> Result<PtySize, anyhow::Error> {
        unimplemented!()
    }
    fn try_clone_reader(&self) -> Result<Box<dyn std::io::Read + Send>, anyhow::Error> {
        unimplemented!()
    }
    fn take_writer(&self) -> Result<Box<dyn std::io::Write + Send>, anyhow::Error> {
        unimplemented!()
    }
    #[cfg(unix)]
    fn process_group_leader(&self) -> Option<i32> {
        None
    }
    #[cfg(unix)]
    fn as_raw_fd(&self) -> Option<std::os::fd::RawFd> {
        None
    }
    #[cfg(unix)]
    fn tty_name(&self) -> Option<std::path::PathBuf> {
        None
    }
}

fn spawn(manager: &PtyManager, id: &str) {
    let cmd = vec![SHELL.to_owned()];
    let cwd = std::env::temp_dir();
    let settings = SpawnSettings::default();
    manager
        .spawn_with_sink(
            SpawnRequest {
                id: id.to_owned(),
                cmd: &cmd,
                cwd: Path::new(&cwd),
                rows: 24,
                cols: 80,
                settings: &settings,
                env_profile: None,
                agent: None,
                kind: HarnessKind::Byoh,
                harness_config: None,
                secret_env: Vec::new(),
                sidecar: None,
            },
            None,
            None,
            None,
        )
        .expect("spawn");
}

#[test]
fn a_kill_stuck_closing_the_console_does_not_block_other_ptys() {
    let manager = PtyManager::new();
    spawn(&manager, "a");
    spawn(&manager, "b");

    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    {
        let map = manager.inner.lock();
        let pty = map.get("a").expect("a is stored");
        *pty.master.lock() = Box::new(BlockingMaster {
            entered: entered_tx,
            release: release_rx,
        });
    }

    let killer = manager.clone();
    let kill = std::thread::spawn(move || killer.kill("a"));
    entered_rx
        .recv_timeout(LONG)
        .expect("kill never reached the console close");

    // The kill is now stuck inside the console close.
    let other = manager.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let alive = other.is_alive("b");
        let pid = other.pid("b");
        let wrote = other.write("b", b"echo hi\r\n").is_ok();
        let _ = done_tx.send((alive, pid.is_some(), wrote));
    });
    let seen = done_rx.recv_timeout(LONG);

    // Always let the kill finish, so a failure reports instead of hanging.
    release_tx.send(()).expect("release");
    kill.join().expect("kill thread");
    manager.kill("b");

    let (alive, has_pid, wrote) = seen.expect("other calls were blocked behind the kill (#839)");
    assert!(alive && has_pid && wrote);
    assert!(manager.pid("a").is_none(), "a is gone");
}
