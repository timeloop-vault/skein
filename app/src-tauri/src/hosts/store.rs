//! `hosts.json`: the host list, beside `skein.db`. No secrets in it.

use std::fmt;
use std::path::{Path, PathBuf};

use super::model::HostList;

pub(crate) const HOSTS_FILE: &str = "hosts.json";

/// A failure to read or write the file. The message names the file and never
/// quotes its contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StoreError {
    Read(String),
    /// The file exists and is not a valid host list. It is left untouched: a
    /// later `save` overwrites it only because the caller chose to.
    Corrupt(String),
    Write(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(m) | Self::Corrupt(m) | Self::Write(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StoreError {}

pub(crate) fn file_path(dir: &Path) -> PathBuf {
    dir.join(HOSTS_FILE)
}

/// A missing file is an empty list; an unreadable or unparseable one is an
/// error, never an empty list.
pub(crate) fn load(dir: &Path) -> Result<HostList, StoreError> {
    let path = file_path(dir);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HostList::default()),
        Err(e) => {
            return Err(StoreError::Read(format!(
                "could not read {HOSTS_FILE}: {e}"
            )));
        }
    };
    serde_json::from_str(&raw).map_err(|e| {
        StoreError::Corrupt(format!(
            "{HOSTS_FILE} is not a valid host list ({e}); fix or remove the file, Skein will not replace it"
        ))
    })
}

/// Temp file + rename, so an interrupted save can't leave half a file.
pub(crate) fn save(dir: &Path, list: &HostList) -> Result<(), StoreError> {
    let path = file_path(dir);
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(list)
        .map_err(|e| StoreError::Write(format!("could not encode {HOSTS_FILE}: {e}")))?;
    std::fs::write(&tmp, body)
        .map_err(|e| StoreError::Write(format!("could not write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| StoreError::Write(format!("could not replace {HOSTS_FILE}: {e}")))?;
    Ok(())
}
