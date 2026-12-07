//! The single-instance guard of the tray helper: the app starts the helper on
//! every launch, so a duplicate must notice and leave. The process that owns
//! the icon holds an exclusive OS lock on `<data_dir>/skein-tray.lock` for its
//! life. The OS releases it on death; the file is never deleted.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LOCK_FILE: &str = "skein-tray.lock";

/// Why the lock was not taken.
#[derive(Debug)]
pub enum LockError {
    /// Another helper on this data dir owns the icon.
    Held,
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held => write!(f, "another tray helper already holds the lock"),
            Self::Io { path, source } => {
                write!(f, "cannot take the tray lock {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for LockError {}

/// Proof that this process owns the tray icon. Keep it alive until exit.
#[derive(Debug)]
pub struct TrayLock {
    _file: File,
}

/// Takes the exclusive lock in `data_dir`, which must exist. Never blocks.
///
/// # Errors
/// `Held` when another process owns it, `Io` for anything else.
pub fn acquire(data_dir: &Path) -> Result<TrayLock, LockError> {
    let path = data_dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| LockError::Io {
            path: path.clone(),
            source,
        })?;
    match file.try_lock() {
        Ok(()) => Ok(TrayLock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(LockError::Held),
        Err(TryLockError::Error(source)) => Err(LockError::Io { path, source }),
    }
}

/// How long a held lock is retried: a restarting daemon's old helper may
/// still be exiting while the new one starts.
pub const RETRY_FOR: Duration = Duration::from_secs(3);
/// The pause between two attempts.
pub const RETRY_EVERY: Duration = Duration::from_millis(200);

/// [`acquire`], but a held lock is retried every [`RETRY_EVERY`] for up to
/// [`RETRY_FOR`] before `Held` is believed. Any other error returns at once.
///
/// # Errors
/// As [`acquire`].
pub fn acquire_with_retry(data_dir: &Path) -> Result<TrayLock, LockError> {
    retry_held(|| acquire(data_dir), std::thread::sleep)
}

/// The retry policy with the attempt and the sleep injected. The bound is
/// counted in slept time, so a fake `sleep` needs no clock.
fn retry_held<T>(
    mut attempt: impl FnMut() -> Result<T, LockError>,
    mut sleep: impl FnMut(Duration),
) -> Result<T, LockError> {
    let mut waited = Duration::ZERO;
    loop {
        match attempt() {
            Err(LockError::Held) if waited < RETRY_FOR => {
                sleep(RETRY_EVERY);
                waited += RETRY_EVERY;
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_acquire_while_held_reports_held() {
        let dir = tempfile::TempDir::new().unwrap();
        let _first = acquire(dir.path()).unwrap();
        let err = acquire(dir.path()).unwrap_err();
        assert!(matches!(err, LockError::Held), "{err:?}");
    }

    #[test]
    fn a_dropped_guard_leaves_a_lock_that_can_be_taken_again() {
        let dir = tempfile::TempDir::new().unwrap();
        drop(acquire(dir.path()).unwrap());
        assert!(dir.path().join(LOCK_FILE).is_file());
        let _again = acquire(dir.path()).unwrap();
    }

    #[test]
    fn a_missing_data_dir_is_an_io_error_not_held() {
        let dir = tempfile::TempDir::new().unwrap();
        let err = acquire(&dir.path().join("missing")).unwrap_err();
        assert!(matches!(err, LockError::Io { .. }), "{err:?}");
    }

    #[test]
    fn a_lock_released_during_the_retries_is_taken() {
        let mut held_for = 4;
        let mut slept = Vec::new();
        let got = retry_held(
            || {
                if held_for == 0 {
                    Ok(())
                } else {
                    held_for -= 1;
                    Err(LockError::Held)
                }
            },
            |d| slept.push(d),
        );
        assert!(got.is_ok());
        assert_eq!(slept, vec![RETRY_EVERY; 4]);
    }

    #[test]
    fn a_lock_held_throughout_gives_up_after_the_bound() {
        let mut attempts = 0;
        let mut slept = Duration::ZERO;
        let got: Result<(), _> = retry_held(
            || {
                attempts += 1;
                Err(LockError::Held)
            },
            |d| slept += d,
        );
        assert!(matches!(got, Err(LockError::Held)));
        assert_eq!(slept, RETRY_FOR);
        assert_eq!(attempts, 16);
    }

    #[test]
    fn an_io_error_is_not_retried() {
        let mut slept = 0;
        let got: Result<(), _> = retry_held(
            || {
                Err(LockError::Io {
                    path: PathBuf::new(),
                    source: std::io::Error::other("x"),
                })
            },
            |_| slept += 1,
        );
        assert!(matches!(got, Err(LockError::Io { .. })));
        assert_eq!(slept, 0);
    }
}
