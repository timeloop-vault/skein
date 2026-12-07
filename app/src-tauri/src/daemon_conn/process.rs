//! Ending a daemon by its pid, for the one case where it cannot be asked to
//! stop: a protocol mismatch, where it refuses the hello.
//!
//! Accepted cost (docs/skeind-p2b-design.md, "Risks"): a daemon ended this
//! way skips its exit flush, so room edits from the last ~2 seconds can be
//! lost, and on Unix its harness process groups may linger.
#![cfg_attr(
    test,
    expect(dead_code, reason = "tests inject a fake and run no real process")
)]

use std::path::{Path, PathBuf};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Ends this profile's daemon without talking to it. The pid reading and the
/// check that it is really that daemon live behind this, so tests never look
/// at or kill a real process.
pub(crate) trait DaemonProcess: Send + Sync {
    /// Ends the daemon, only when it can be verified to be this profile's.
    ///
    /// # Errors
    /// Nothing was ended: no readable pid, no such process, or another
    /// executable; or the kill was refused. The text says which.
    fn end_daemon(&self) -> Result<(), String>;
}

/// The real thing: `<data_dir>/skeind.pid` and the process list.
pub(super) struct ProfileProcess {
    pub(super) data_dir: PathBuf,
    /// The daemon helper's file name, `skeind` plus the platform suffix.
    pub(super) exe_name: String,
}

impl ProfileProcess {
    pub(super) fn new(data_dir: PathBuf, daemon_name: &str) -> Self {
        Self {
            data_dir,
            exe_name: format!("{daemon_name}{}", std::env::consts::EXE_SUFFIX),
        }
    }
}

/// The pid the daemon's instance lock wrote, if the file is there and clean.
pub(super) fn read_pid(data_dir: &Path) -> Option<u32> {
    std::fs::read_to_string(data_dir.join("skeind.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Whether `exe` is the executable called `expected` (case-insensitive on
/// Windows, where file names are).
pub(super) fn name_matches(exe: &Path, expected: &str) -> bool {
    let Some(name) = exe.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if cfg!(windows) {
        name.eq_ignore_ascii_case(expected)
    } else {
        name == expected
    }
}

impl DaemonProcess for ProfileProcess {
    fn end_daemon(&self) -> Result<(), String> {
        let pid = read_pid(&self.data_dir).ok_or("no usable skeind.pid")?;
        let pid = Pid::from_u32(pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let process = system.process(pid).ok_or("that process is gone")?;
        let exe = process.exe().ok_or("cannot read the process executable")?;
        if !name_matches(exe, &self.exe_name) {
            return Err(format!(
                "pid {pid} is {}, not {}",
                exe.display(),
                self.exe_name
            ));
        }
        if process.kill() {
            Ok(())
        } else {
            Err(format!("could not end pid {pid}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_file_is_read_trimmed_and_garbage_is_none() {
        let dir = tempfile::TempDir::new().unwrap();
        assert_eq!(read_pid(dir.path()), None);
        std::fs::write(dir.path().join("skeind.pid"), "1234\n").unwrap();
        assert_eq!(read_pid(dir.path()), Some(1234));
        std::fs::write(dir.path().join("skeind.pid"), "nope").unwrap();
        assert_eq!(read_pid(dir.path()), None);
    }

    #[test]
    fn name_must_equal_the_daemon_name() {
        let want = format!("skeind{}", std::env::consts::EXE_SUFFIX);
        assert!(name_matches(Path::new("/x/y").join(&want).as_path(), &want));
        assert!(!name_matches(Path::new("/x/skeind-other"), &want));
        assert!(!name_matches(Path::new("/x/skein-app"), &want));
        assert_eq!(
            name_matches(Path::new("/x/SKEIND.EXE"), "skeind.exe"),
            cfg!(windows)
        );
    }
}
