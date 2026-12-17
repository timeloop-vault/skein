//! The start of `skeind update` (#994) that touches the install directory:
//! one update at a time, repair of an interrupted one, the layout check.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use super::install::recover;
use super::messages as msg;

/// The lock file, left on disk.
const LOCK_FILE: &str = ".update.lock";

/// Takes the exclusive update lock of `install_dir`; it is held until the
/// returned file is dropped.
pub fn lock(install_dir: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(install_dir.join(LOCK_FILE))
        .map_err(|e| format!("cannot open the update lock in the install directory: {e}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(msg::ANOTHER_UPDATE.to_owned()),
        Err(TryLockError::Error(e)) => Err(format!("cannot take the update lock: {e}")),
    }
}

/// Whether `name` or its interrupted-update `.old` copy is a directory.
fn has_dir(install_dir: &Path, name: &str) -> bool {
    install_dir.join(name).is_dir() || install_dir.join(format!("{name}.old")).is_dir()
}

/// Checks, without touching the directory, that it looks like a host package
/// install or an interrupted one; then locks, repairs what a crashed update
/// left, and checks that the directory holds the package's two directories.
pub fn prepare(install_dir: &Path) -> Result<File, String> {
    if !has_dir(install_dir, "harness-config") || !has_dir(install_dir, "units") {
        return Err(msg::NOT_INSTALLED.to_owned());
    }
    let held = lock(install_dir)?;
    recover(install_dir);
    if install_dir.join("harness-config").is_dir() && install_dir.join("units").is_dir() {
        Ok(held)
    } else {
        Err(msg::NOT_INSTALLED.to_owned())
    }
}

/// The directory of this executable.
pub fn exe_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|_| msg::NOT_INSTALLED.to_owned())?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| msg::NOT_INSTALLED.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(d: &Path) {
        std::fs::create_dir_all(d.join("harness-config")).unwrap();
        std::fs::create_dir_all(d.join("units")).unwrap();
    }

    #[test]
    fn the_lock_is_exclusive_until_dropped() {
        let d = tempfile::tempdir().unwrap();
        let first = lock(d.path()).unwrap();
        assert_eq!(lock(d.path()).unwrap_err(), msg::ANOTHER_UPDATE);
        drop(first);
        assert!(lock(d.path()).is_ok());
        assert!(d.path().join(LOCK_FILE).is_file());
    }

    #[test]
    fn an_interrupted_update_is_repaired_before_the_layout_check() {
        let d = tempfile::tempdir().unwrap();
        dirs(d.path());
        std::fs::rename(
            d.path().join("harness-config"),
            d.path().join("harness-config.old"),
        )
        .unwrap();
        assert!(prepare(d.path()).is_ok());
        assert!(d.path().join("harness-config").is_dir());
        assert!(!d.path().join("harness-config.old").exists());
    }

    #[test]
    fn a_directory_without_the_package_layout_is_refused() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(prepare(d.path()).unwrap_err(), msg::NOT_INSTALLED);
        assert!(!d.path().join(LOCK_FILE).exists());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn only_old_directories_pass_the_pre_check_and_are_repaired() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("harness-config.old")).unwrap();
        std::fs::create_dir_all(d.path().join("units.old")).unwrap();
        assert!(prepare(d.path()).is_ok());
        assert!(d.path().join("harness-config").is_dir());
        assert!(d.path().join("units").is_dir());
    }

    #[test]
    fn prepare_refuses_while_another_update_holds_the_lock() {
        let d = tempfile::tempdir().unwrap();
        dirs(d.path());
        let _held = prepare(d.path()).unwrap();
        assert_eq!(prepare(d.path()).unwrap_err(), msg::ANOTHER_UPDATE);
    }
}
