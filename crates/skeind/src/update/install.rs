//! Replaces the installed files with a staged package (#994). `skeind` is
//! never missing: the directories swap first, the binary rename is the commit.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The staging directory inside the install directory.
pub const STAGING_DIR: &str = ".update-staging";

/// The two directories the package installs beside the binary.
const DIRS: [&str; 2] = ["harness-config", "units"];

/// Where the caller stages a package for `install_dir`.
pub fn staging_path(install_dir: &Path) -> PathBuf {
    install_dir.join(STAGING_DIR)
}

fn old_of(install_dir: &Path, name: &str) -> PathBuf {
    install_dir.join(format!("{name}.old"))
}

/// Repairs what an interrupted replace left: a missing directory comes back
/// from its `.old`, a leftover `.old` beside a present directory is removed.
pub fn recover(install_dir: &Path) {
    for name in DIRS {
        let dir = install_dir.join(name);
        let old = old_of(install_dir, name);
        if !old.exists() {
            continue;
        }
        if dir.exists() {
            let _ = fs::remove_dir_all(&old);
        } else {
            let _ = fs::rename(&old, &dir);
        }
    }
}

/// Moves the staged `skeind`, `harness-config` and `units` into `install_dir`.
/// `staged` must be on the same filesystem.
pub fn replace(install_dir: &Path, staged: &Path) -> Result<(), String> {
    recover(install_dir);
    let new_bin = staged.join("skeind");
    if !new_bin.is_file() {
        return Err("the staged package has no skeind binary".to_string());
    }
    for name in DIRS {
        if !staged.join(name).is_dir() {
            return Err(format!("the staged package has no {name} directory"));
        }
    }
    let mut done: Vec<&str> = Vec::new();
    for name in DIRS {
        if let Err(e) = swap_dir(install_dir, staged, name) {
            return Err(with_rollback(e, undo(install_dir, staged, &done)));
        }
        done.push(name);
    }
    if let Err(e) = fs::rename(&new_bin, install_dir.join("skeind")) {
        return Err(with_rollback(
            format!("cannot replace skeind: {e}"),
            undo(install_dir, staged, &done),
        ));
    }
    for name in DIRS {
        let _ = fs::remove_dir_all(old_of(install_dir, name));
    }
    Ok(())
}

/// Current directory to `.old` (when present), staged one into place.
fn swap_dir(install_dir: &Path, staged: &Path, name: &str) -> Result<(), String> {
    let dir = install_dir.join(name);
    let old = old_of(install_dir, name);
    let had = dir.exists();
    if had {
        fs::rename(&dir, &old).map_err(|e| format!("cannot move {name} aside: {e}"))?;
    }
    if let Err(e) = fs::rename(staged.join(name), &dir) {
        let back = if had {
            fs::rename(&old, &dir).map_err(|e| format!("cannot put {name} back: {e}"))
        } else {
            Ok(())
        };
        return Err(with_rollback(format!("cannot install {name}: {e}"), back));
    }
    Ok(())
}

/// The error to report: `cause` alone when the rollback worked, else with
/// what the rollback could not do.
fn with_rollback(cause: String, rollback: Result<(), String>) -> String {
    match rollback {
        Ok(()) => cause,
        Err(failed) => format!(
            "{cause}; rolling back also failed ({failed}); the install may be inconsistent; run skeind update again"
        ),
    }
}

/// Puts the swapped directories back: the new one returns to staging, the
/// old one to its place. A directory that had no old copy is left staged.
/// Tries every directory; the error lists each step that failed.
fn undo(install_dir: &Path, staged: &Path, done: &[&str]) -> Result<(), String> {
    let mut failed: Vec<String> = Vec::new();
    for name in done.iter().rev() {
        let dir = install_dir.join(name);
        let old = old_of(install_dir, name);
        if let Err(e) = move_back(&dir, &staged.join(name), &old) {
            failed.push(format!("{name}: {e}"));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join(", "))
    }
}

fn move_back(dir: &Path, staged_dir: &Path, old: &Path) -> io::Result<()> {
    fs::rename(dir, staged_dir)?;
    if old.exists() {
        fs::rename(old, dir)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
