//! Whether this daemon may listen. On Windows the data folder, which holds
//! the TLS key and the paired devices, must be private.

use std::path::Path;

/// The refusal code for a data folder other accounts can reach, or one whose
/// access rights cannot be read.
pub const DATA_DIR_NOT_PRIVATE: &str = "data_dir_not_private";

/// The refusal code while `data_dir` forbids listening, or `None`. Reads the
/// folder's access rights from disk.
#[cfg(windows)]
#[must_use]
pub fn listen_refusal(data_dir: &Path) -> Option<&'static str> {
    match skein_pipe::dir_is_private(data_dir) {
        Ok(true) => None,
        Ok(false) => Some(DATA_DIR_NOT_PRIVATE),
        Err(error) => {
            tracing::warn!(
                %error,
                data_dir = %data_dir.display(),
                "cannot read the data folder's access rights"
            );
            Some(DATA_DIR_NOT_PRIVATE)
        }
    }
}

/// No check on this system: always `None`.
#[cfg(not(windows))]
#[must_use]
pub fn listen_refusal(_data_dir: &Path) -> Option<&'static str> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(not(windows))]
    #[test]
    fn nothing_is_refused_off_windows() {
        let dir = TempDir::new().unwrap();
        assert_eq!(listen_refusal(dir.path()), None);
        assert_eq!(listen_refusal(&dir.path().join("missing")), None);
    }

    /// Changes the access list of `dir`; false when `icacls` cannot start.
    #[cfg(windows)]
    fn icacls(dir: &Path, change: &[&str]) -> bool {
        match std::process::Command::new("icacls")
            .arg(dir)
            .args(change)
            .output()
        {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "icacls {change:?}: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                true
            }
            Err(e) => {
                eprintln!("skipped: icacls cannot be started: {e}");
                false
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_everyone_may_read_is_refused_until_the_grant_is_removed() {
        let dir = TempDir::new().unwrap();
        assert_eq!(listen_refusal(dir.path()), None);
        // Everyone by its SID, whatever the display language.
        if !icacls(dir.path(), &["/grant", "*S-1-1-0:(R)"]) {
            return;
        }
        assert_eq!(listen_refusal(dir.path()), Some(DATA_DIR_NOT_PRIVATE));
        assert!(icacls(dir.path(), &["/remove", "*S-1-1-0"]));
        assert_eq!(listen_refusal(dir.path()), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_whose_access_list_cannot_be_read_is_refused() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            listen_refusal(&dir.path().join("missing")),
            Some(DATA_DIR_NOT_PRIVATE)
        );
    }
}
