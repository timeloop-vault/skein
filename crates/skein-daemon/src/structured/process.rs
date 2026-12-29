//! The adapter as a child process with piped stdio (#937).
//!
//! Spawned like the opencode sidecar (`env_clear` + an owned environment, git
//! variables removed, `CREATE_NO_WINDOW`), then given the same after-spawn
//! treatment as a PTY child: a process tree (so [`AdapterProcess::kill`] ends
//! the adapter and the Claude Code it starts) and the lowered priority.
//! The environment passed in must already be the cleaned harness environment:
//! the adapter forwards all of it to Claude Code.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use skein_procprio::ProcessTree;

use crate::spawn_settings::ChildPriority;

use super::adapter::AdapterError;

/// Tells the adapter which Claude Code to run.
pub const CLAUDE_EXECUTABLE_VAR: &str = "CLAUDE_CODE_EXECUTABLE";
/// Pins the adapter's protocol version.
pub const PROTOCOL_VAR: &str = "CLAUDE_AGENT_ACP_PROTOCOL";
const PROTOCOL_VALUE: &str = "v1";

/// Git variables a hook may have exported; none may reach the child.
const GIT_ENV: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

pub(super) const POLL: Duration = Duration::from_millis(25);

fn same_key(a: &std::ffi::OsStr, b: &str) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// `env` with the two adapter variables set, replacing any inherited value.
#[must_use]
pub fn layered_env(env: &[(OsString, OsString)], claude: &Path) -> Vec<(OsString, OsString)> {
    let mut out: Vec<_> = env
        .iter()
        .filter(|(k, _)| !same_key(k, CLAUDE_EXECUTABLE_VAR) && !same_key(k, PROTOCOL_VAR))
        .cloned()
        .collect();
    out.push((CLAUDE_EXECUTABLE_VAR.into(), claude.as_os_str().to_owned()));
    out.push((PROTOCOL_VAR.into(), PROTOCOL_VALUE.into()));
    out
}

/// A command with exactly `env` as its environment, no console window and, on
/// Unix, its own process group (the tree kill needs a group leader). A `.cmd`
/// shim runs through std's own batch-file handling.
pub(super) fn base_command(
    program: &Path,
    cwd: Option<&Path>,
    env: &[(OsString, OsString)],
) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    for k in GIT_ENV {
        cmd.env_remove(k);
    }
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd
}

/// End a child that is still unreaped, its whole tree when one is attached.
pub(super) fn kill_now(child: &mut Child, tree: Option<&ProcessTree>) {
    if let Some(tree) = tree {
        let _ = tree.kill();
    }
    let _ = child.kill();
    let _ = child.wait();
}

struct Shared {
    child: Mutex<Child>,
    tree: Option<ProcessTree>,
    exited: AtomicBool,
    /// True once the child is gone; the condvar's predicate.
    done: Mutex<bool>,
    changed: Condvar,
}

/// A running adapter. Dropping it ends the child.
pub struct AdapterProcess {
    shared: Arc<Shared>,
    pid: u32,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
}

impl AdapterProcess {
    /// Start `program` in `cwd` with `env` plus the two adapter variables.
    /// `on_exit` is called once, from the waiter thread, with the exit code
    /// (`None` when killed by a signal).
    ///
    /// # Errors
    /// [`AdapterError::SpawnFailed`].
    pub fn spawn(
        program: &Path,
        cwd: &Path,
        env: &[(OsString, OsString)],
        claude_program: &Path,
        priority: ChildPriority,
        on_exit: Box<dyn FnOnce(Option<i32>) + Send>,
    ) -> Result<Self, AdapterError> {
        let env = layered_env(env, claude_program);
        let mut cmd = base_command(program, Some(cwd), &env);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            tracing::warn!(error = %e, "structured adapter spawn failed");
            AdapterError::SpawnFailed(format!("{:?}", e.kind()))
        })?;
        let pid = child.id();
        // Same order as a PTY child: tree first, it narrows the escape window.
        let tree = attach_tree(pid);
        lower_priority(pid, priority);
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        if let Some(stderr) = child.stderr.take() {
            drain_stderr(stderr, pid);
        }
        let shared = Arc::new(Shared {
            child: Mutex::new(child),
            tree,
            exited: AtomicBool::new(false),
            done: Mutex::new(false),
            changed: Condvar::new(),
        });
        let waiter = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("skein-acp-wait".into())
            .spawn(move || wait_loop(&waiter, on_exit))
            .map_err(|e| {
                kill_shared(&shared);
                AdapterError::SpawnFailed(format!("{:?}", e.kind()))
            })?;
        Ok(Self {
            shared,
            pid,
            stdin,
            stdout,
        })
    }

    /// The adapter's pid.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The pipes for `acp::Connection::start`; `None` once taken.
    pub fn take_stdio(&mut self) -> Option<(ChildStdout, ChildStdin)> {
        Some((self.stdout.take()?, self.stdin.take()?))
    }

    /// Close our stdin (the adapter exits by itself on that) and wait up to
    /// `timeout` for it to exit. If the connection owns the stdin, dropping
    /// the connection's writer is what closes it. Returns whether it exited.
    pub fn close_stdin_and_wait(&mut self, timeout: Duration) -> bool {
        self.stdin = None;
        let deadline = Instant::now() + timeout;
        let mut done = lock(&self.shared.done);
        while !*done {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            done = self
                .shared
                .changed
                .wait_timeout(done, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        true
    }

    /// End the adapter and everything under it. Idempotent, and safe after
    /// the adapter exited.
    pub fn kill(&self) {
        kill_shared(&self.shared);
    }
}

impl Drop for AdapterProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn kill_shared(shared: &Shared) {
    let exited = shared.exited.load(Ordering::Acquire);
    // On Unix a reaped leader's group id may be reused: tree kill only while
    // it lives. On Windows the job still holds leftovers after the exit.
    // Leftovers of an adapter that exited by itself (a Claude Code child that
    // outlives it) are ended by the waiter at the reap (`end_leftovers`),
    // the one safe moment. A later kill must still not signal a reaped
    // leader's group: once it emptied, its id may belong to a stranger.
    if let Some(tree) = &shared.tree
        && (cfg!(windows) || !exited)
        && tree.kill().is_ok()
    {
        return;
    }
    if !exited {
        let _ = lock(&shared.child).kill();
    }
}

fn wait_loop(shared: &Shared, on_exit: Box<dyn FnOnce(Option<i32>) + Send>) {
    let code = loop {
        let result = lock(&shared.child).try_wait();
        match result {
            Ok(Some(status)) => {
                // First: from here no other kill signals the reaped group.
                shared.exited.store(true, Ordering::Release);
                end_leftovers(shared);
                break status.code();
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => {
                tracing::warn!(error = %e, "structured adapter wait failed");
                break None;
            }
        }
    };
    shared.exited.store(true, Ordering::Release);
    *lock(&shared.done) = true;
    shared.changed.notify_all();
    on_exit(code);
}

/// Called right after the waiter reaped the adapter and set `exited`, so no
/// other kill signals the group any more: the group id cannot have been
/// recycled yet, so anything still in the group is a leftover and is ended
/// (what the Windows job does at the stop).
#[cfg(unix)]
fn end_leftovers(shared: &Shared) {
    let Some(tree) = &shared.tree else { return };
    if !tree.has_members() {
        return;
    }
    tracing::info!("structured adapter exited with processes left in its group; ending them");
    if let Err(e) = tree.kill() {
        tracing::warn!(error = %e, "structured adapter leftovers could not be ended");
    }
}

#[cfg(not(unix))]
fn end_leftovers(_shared: &Shared) {}

fn attach_tree(pid: u32) -> Option<ProcessTree> {
    match ProcessTree::attach(pid) {
        Ok(tree) => Some(tree),
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => None,
        Err(e) => {
            tracing::warn!(pid, error = %e, "structured adapter could not attach process tree");
            None
        }
    }
}

fn lower_priority(pid: u32, priority: ChildPriority) {
    if priority == ChildPriority::Normal {
        return;
    }
    if let Err(e) = skein_procprio::lower_priority(pid) {
        tracing::warn!(pid, error = %e, "structured adapter could not lower priority");
    }
}

/// stderr can carry the account email: only counts are kept, at debug.
fn drain_stderr(stderr: std::process::ChildStderr, pid: u32) {
    let spawned = std::thread::Builder::new()
        .name("skein-acp-stderr".into())
        .spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = Vec::new();
            let (mut lines, mut bytes) = (0_u64, 0_u64);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        lines += 1;
                        bytes += n as u64;
                    }
                }
            }
            tracing::debug!(pid, lines, bytes, "structured adapter stderr closed");
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "structured adapter stderr drain thread failed");
    }
}
