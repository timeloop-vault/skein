//! The single-instance lock on a daemon's data dir (#798): two daemons on one
//! `skein.db` overwrite each other's rooms, so the process that owns the data
//! dir holds an exclusive OS lock on `<data_dir>/skeind.lock` for its life.
//!
//! The lock is released when the guard drops or the process dies, so a lock
//! left by a crashed daemon recovers by itself. The file is never deleted.
//! The holder's pid goes in a separate `skeind.pid`, best effort, because on
//! Windows an exclusively locked file cannot be read through another handle.
//! A guard that drops removes `skeind.pid` while it still holds the lock, but
//! only if the file still names this process, so a clean stop leaves no pid.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

const LOCK_FILE: &str = "skeind.lock";
const PID_FILE: &str = "skeind.pid";

/// Why the lock was not taken.
#[derive(Debug)]
pub enum InstanceLockError {
    /// Another process holds it; `pid` is what its pid file says, if readable.
    Held { data_dir: PathBuf, pid: Option<u32> },
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for InstanceLockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held { data_dir, pid } => {
                write!(
                    f,
                    "another Skein daemon is already running on {}",
                    data_dir.display()
                )?;
                if let Some(pid) = pid {
                    write!(f, " (pid {pid})")?;
                }
                write!(
                    f,
                    "; two daemons on one skein.db would overwrite each other's rooms"
                )
            }
            Self::Io { path, source } => {
                write!(
                    f,
                    "cannot take the daemon lock {}: {source}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for InstanceLockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Held { .. } => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

/// Proof that this process owns the data dir. Keep it alive until exit.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    pid_path: PathBuf,
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // Runs before the fields drop, so the lock is still held here.
        let ours = std::fs::read_to_string(&self.pid_path)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            == Some(std::process::id());
        if ours {
            let _ = std::fs::remove_file(&self.pid_path);
        }
    }
}

/// Takes the exclusive lock on `data_dir`, creating the dir if missing.
/// Never blocks.
///
/// # Errors
/// `Held` when another process owns the data dir, `Io` for anything else.
pub fn acquire(data_dir: &Path) -> Result<InstanceLock, InstanceLockError> {
    std::fs::create_dir_all(data_dir).map_err(|source| InstanceLockError::Io {
        path: data_dir.to_path_buf(),
        source,
    })?;
    let lock_path = data_dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|source| InstanceLockError::Io {
            path: lock_path.clone(),
            source,
        })?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(InstanceLockError::Held {
                data_dir: data_dir.to_path_buf(),
                pid: read_pid(data_dir),
            });
        }
        Err(TryLockError::Error(source)) => {
            return Err(InstanceLockError::Io {
                path: lock_path,
                source,
            });
        }
    }
    let pid_path = data_dir.join(PID_FILE);
    if let Err(e) = std::fs::write(&pid_path, std::process::id().to_string()) {
        tracing::warn!(path = %pid_path.display(), error = %e, "could not write the daemon pid file");
    }
    Ok(InstanceLock {
        _file: file,
        pid_path,
    })
}

fn read_pid(data_dir: &Path) -> Option<u32> {
    std::fs::read_to_string(data_dir.join(PID_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquires_on_a_fresh_dir_and_creates_the_lock_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let _lock = acquire(dir.path()).unwrap();
        assert!(dir.path().join(LOCK_FILE).is_file());
    }

    #[test]
    fn acquires_on_a_data_dir_that_does_not_exist_yet() {
        let dir = tempfile::TempDir::new().unwrap();
        let data = dir.path().join("nested").join("data");
        let _lock = acquire(&data).unwrap();
        assert!(data.join(LOCK_FILE).is_file());
    }

    #[test]
    fn a_second_acquire_while_held_reports_this_process() {
        let dir = tempfile::TempDir::new().unwrap();
        let _first = acquire(dir.path()).unwrap();
        let err = acquire(dir.path()).unwrap_err();
        let InstanceLockError::Held { data_dir, pid } = &err else {
            panic!("expected Held, got {err:?}");
        };
        assert_eq!(data_dir, dir.path());
        assert_eq!(*pid, Some(std::process::id()));
        let text = err.to_string();
        assert!(text.contains("already running"), "{text}");
        assert!(text.contains(&dir.path().display().to_string()), "{text}");
    }

    #[test]
    fn a_dropped_guard_leaves_a_lock_that_can_be_taken_again() {
        let dir = tempfile::TempDir::new().unwrap();
        drop(acquire(dir.path()).unwrap());
        assert!(dir.path().join(LOCK_FILE).is_file());
        assert!(!dir.path().join(PID_FILE).exists());
        let _again = acquire(dir.path()).unwrap();
    }

    #[test]
    fn a_dropped_guard_leaves_a_pid_file_holding_another_pid() {
        let dir = tempfile::TempDir::new().unwrap();
        let lock = acquire(dir.path()).unwrap();
        let other = (std::process::id() + 1).to_string();
        std::fs::write(dir.path().join(PID_FILE), &other).unwrap();
        drop(lock);
        let left = std::fs::read_to_string(dir.path().join(PID_FILE)).unwrap();
        assert_eq!(left, other);
    }

    #[test]
    fn leftover_files_with_a_garbage_pid_do_not_block_acquire() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join(LOCK_FILE), "stale").unwrap();
        std::fs::write(dir.path().join(PID_FILE), "not a pid").unwrap();
        let _lock = acquire(dir.path()).unwrap();
        let written = std::fs::read_to_string(dir.path().join(PID_FILE)).unwrap();
        assert_eq!(written, std::process::id().to_string());
    }

    #[test]
    fn a_held_lock_with_an_unparseable_pid_file_reports_no_pid() {
        let dir = tempfile::TempDir::new().unwrap();
        let _first = acquire(dir.path()).unwrap();
        std::fs::write(dir.path().join(PID_FILE), "garbage").unwrap();
        let err = acquire(dir.path()).unwrap_err();
        assert!(
            matches!(err, InstanceLockError::Held { pid: None, .. }),
            "{err:?}"
        );
        assert!(!err.to_string().contains("(pid"), "{err}");
    }
}
