//! Taking the data dir lock while the daemon before this one is still letting
//! go of it (#1090).
//!
//! A stopping daemon closes its socket while it is still ending its harness
//! trees, and holds `skeind.lock` until it exits. A client that only waits for
//! the socket starts the next daemon inside that gap. So a held lock is
//! waited for while nobody serves the profile's endpoint, and refused at once
//! when a daemon does.

use std::future::Future;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use skein_client::{Client, ConnectError};
use skein_daemon::instance_lock::{self, InstanceLock, InstanceLockError};
use skein_proto::wire::{ClientKind, Endpoint, Hello};

/// The longest a held lock is waited for. It must stay below the app's 30 s
/// `start_timeout` (`app/src-tauri/src/daemon_conn/mod.rs`), so the app hears
/// the refusal instead of giving up first.
const WAIT_BOUND: Duration = Duration::from_secs(20);
/// The pause between two attempts.
const WAIT_EVERY: Duration = Duration::from_millis(100);

/// Why the lock was not taken.
#[derive(Debug)]
pub enum LockWaitError {
    /// The lock's own answer: a daemon is serving, or an IO failure.
    Lock(InstanceLockError),
    /// Held for the whole bound with nobody serving.
    TimedOut {
        held: InstanceLockError,
        bound: Duration,
    },
}

impl std::fmt::Display for LockWaitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lock(e) => e.fmt(f),
            Self::TimedOut { held, bound } => {
                write!(f, "{held}; it did not let go within {} s", bound.as_secs())
            }
        }
    }
}

impl std::error::Error for LockWaitError {}

/// Takes the lock on `data_dir`, waiting while its holder no longer (or does
/// not yet) serve the profile's endpoint. The duration is how long it waited,
/// `None` when the first attempt got the lock.
///
/// # Errors
/// As [`instance_lock::acquire`], and `TimedOut` after [`WAIT_BOUND`].
pub async fn acquire(
    identifier: &str,
    data_dir: &Path,
) -> Result<(InstanceLock, Option<Duration>), LockWaitError> {
    let endpoint = Endpoint::for_profile(identifier, data_dir);
    wait_for_release(
        || instance_lock::acquire(data_dir),
        || async {
            let hello = Hello::new(ClientKind::Cli, vec![]);
            nobody_serving(Client::connect(&endpoint, hello).await.err().as_ref())
        },
        WAIT_EVERY,
        WAIT_BOUND,
    )
    .await
}

/// Reads a probe's outcome (`None` = connected): whether no daemon is serving,
/// or the probe should be tried again.
fn nobody_serving(error: Option<&ConnectError>) -> bool {
    match error {
        Some(ConnectError::NotRunning) => true,
        // Windows: a closing daemon has dropped its listening pipe instance
        // while open connections keep the name alive, so every instance is
        // busy. A serving daemon always has a free one.
        Some(ConnectError::Io(e)) => {
            (cfg!(windows) && e.raw_os_error() == Some(ERROR_PIPE_BUSY))
                // The holder closed its socket with the probe in flight. A
                // serving daemon does not do this repeatedly, so the next
                // probe settles it.
                || matches!(
                    e.kind(),
                    ErrorKind::UnexpectedEof
                        | ErrorKind::ConnectionReset
                        | ErrorKind::BrokenPipe
                        | ErrorKind::ConnectionAborted
                )
        }
        _ => false,
    }
}

const ERROR_PIPE_BUSY: i32 = 231;

/// The wait policy with the attempt, the probe (true = nobody serving) and
/// the pause and bound injected. The bound is on elapsed time, probes
/// included.
async fn wait_for_release<T, P>(
    mut attempt: impl FnMut() -> Result<T, InstanceLockError>,
    mut nobody_serving: impl FnMut() -> P,
    every: Duration,
    bound: Duration,
) -> Result<(T, Option<Duration>), LockWaitError>
where
    P: Future<Output = bool>,
{
    let started = tokio::time::Instant::now();
    let mut waited = false;
    loop {
        let held = match attempt() {
            Ok(lock) => return Ok((lock, waited.then(|| started.elapsed()))),
            Err(held @ InstanceLockError::Held { .. }) => held,
            Err(e) => return Err(LockWaitError::Lock(e)),
        };
        if started.elapsed() >= bound {
            return Err(LockWaitError::TimedOut { held, bound });
        }
        if !nobody_serving().await {
            return Err(LockWaitError::Lock(held));
        }
        waited = true;
        tokio::time::sleep(every).await;
    }
}

#[cfg(test)]
#[path = "lock_wait_tests.rs"]
mod tests;
