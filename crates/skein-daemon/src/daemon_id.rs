//! The daemon's persistent identity (#976): a UUID v4 minted once and kept
//! in `<data_dir>/daemon-id`, so a client can tell "the same host" across
//! restarts (the per-run `instanceId` changes every start). The host name is
//! display only.

use std::fs;
use std::io;
use std::path::Path;

use uuid::Uuid;

/// The id file, directly in the data dir: one line, the UUID.
pub const DAEMON_ID_FILE: &str = "daemon-id";

/// Shown when the OS reports no host name.
const UNKNOWN_HOST: &str = "unknown host";

/// Who this daemon is: stable id plus a display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonIdentity {
    pub daemon_id: String,
    pub host_name: String,
}

impl DaemonIdentity {
    /// Loads (or first creates) the id in `data_dir` and reads the host name.
    ///
    /// # Errors
    /// See [`load_or_create`].
    pub fn load(data_dir: &Path) -> io::Result<Self> {
        Ok(Self {
            daemon_id: load_or_create(data_dir)?,
            host_name: host_name(),
        })
    }
}

/// The machine's host name, or a placeholder.
#[must_use]
pub fn host_name() -> String {
    sysinfo::System::host_name()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_HOST.to_owned())
}

/// Returns the id stored in `<data_dir>/daemon-id`, creating it (atomically:
/// temp file, then rename) when the file is missing.
///
/// A file that exists but is not a UUID is an error and is never replaced: a
/// silently new id would make every client see a different host.
///
/// # Errors
/// The file or directory cannot be read or written, or holds garbage.
pub fn load_or_create(data_dir: &Path) -> io::Result<String> {
    let path = data_dir.join(DAEMON_ID_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => Uuid::parse_str(text.trim())
            .map(|id| id.to_string())
            .map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{} does not hold a UUID ({e}); fix or delete it to mint a new daemon id",
                        path.display()
                    ),
                )
            }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(data_dir)?;
            let id = Uuid::new_v4().to_string();
            let tmp = data_dir.join(format!("{DAEMON_ID_FILE}.tmp"));
            fs::write(&tmp, format!("{id}\n"))?;
            fs::rename(&tmp, &path)?;
            tracing::info!(daemon_id = %id, "daemon: minted a new daemon id");
            Ok(id)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_load_creates_and_the_second_returns_the_same_id() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_create(dir.path()).unwrap();
        assert!(Uuid::parse_str(&first).is_ok());
        // A "restart": a fresh load on the same data dir.
        assert_eq!(load_or_create(dir.path()).unwrap(), first);
        assert!(!dir.path().join("daemon-id.tmp").exists());
    }

    #[test]
    fn another_data_dir_gets_another_id() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        assert_ne!(
            load_or_create(a.path()).unwrap(),
            load_or_create(b.path()).unwrap()
        );
    }

    #[test]
    fn garbage_fails_loudly_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DAEMON_ID_FILE);
        fs::write(&path, "not a uuid").unwrap();
        let err = load_or_create(dir.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read_to_string(&path).unwrap(), "not a uuid");
    }

    #[test]
    fn the_identity_has_a_host_name() {
        let dir = tempfile::tempdir().unwrap();
        let id = DaemonIdentity::load(dir.path()).unwrap();
        assert_ne!(id.host_name, "");
        assert_eq!(id, DaemonIdentity::load(dir.path()).unwrap());
    }
}
