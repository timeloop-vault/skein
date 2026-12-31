//! `<data_dir>/accept.json`. A file that cannot be read is off, never a guess.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use skein_proto::accept::DEFAULT_ACCEPT_PORT;

const SETTINGS_FILE: &str = "accept.json";

/// What the user set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AcceptSettings {
    pub enabled: bool,
    pub address: Option<IpAddr>,
    pub port: u16,
    pub workspace_root: Option<PathBuf>,
}

impl Default for AcceptSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            address: None,
            port: DEFAULT_ACCEPT_PORT,
            workspace_root: None,
        }
    }
}

/// The stored settings, and why they could not be read if they could not. No
/// file is the defaults without an error.
#[must_use]
pub fn load(data_dir: &Path) -> (AcceptSettings, Option<String>) {
    let path = data_dir.join(SETTINGS_FILE);
    let read = match std::fs::read_to_string(&path) {
        Ok(raw) => parse(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AcceptSettings::default()),
        Err(e) => Err(e.to_string()),
    };
    match read {
        Ok(settings) => (settings, None),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "accept settings: unreadable");
            let msg = format!("{} could not be read: {e}", path.display());
            (AcceptSettings::default(), Some(msg))
        }
    }
}

fn parse(raw: &str) -> Result<AcceptSettings, String> {
    let mut settings: AcceptSettings = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if settings.port == 0 {
        return Err("port 0 is not a port".to_owned());
    }
    settings.address = settings.address.map(|a| a.to_canonical());
    Ok(settings)
}

/// Writes the file via a temp file and a rename.
pub fn save(data_dir: &Path, settings: &AcceptSettings) -> Result<(), String> {
    let path = data_dir.join(SETTINGS_FILE);
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, body).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("replacing {}: {e}", path.display()))?;
    tracing::info!(path = %path.display(), "accept settings: saved");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn load_raw(raw: &str) -> (AcceptSettings, Option<String>) {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join(SETTINGS_FILE), raw).unwrap();
        load(dir.path())
    }

    #[test]
    fn a_missing_file_is_the_defaults() {
        let dir = TempDir::new().unwrap();
        let (settings, error) = load(dir.path());
        assert_eq!(settings, AcceptSettings::default());
        assert!(!settings.enabled);
        assert_eq!(settings.port, 7443);
        assert_eq!(error, None);
    }

    #[test]
    fn what_is_saved_is_loaded() {
        let dir = TempDir::new().unwrap();
        let settings = AcceptSettings {
            enabled: true,
            address: Some("::1".parse().unwrap()),
            port: 9000,
            workspace_root: Some(dir.path().to_path_buf()),
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()), (settings, None));
    }

    #[test]
    fn an_unreadable_file_is_off_with_an_error() {
        for raw in [
            "{ not json",
            r#"{"enabled":true,"port":0}"#,
            r#"{"enabled":true,"address":"host"}"#,
        ] {
            let (settings, error) = load_raw(raw);
            assert_eq!(settings, AcceptSettings::default(), "{raw}");
            assert!(error.is_some(), "{raw}");
        }
    }

    #[test]
    fn absent_fields_default_and_unknown_ones_are_ignored() {
        let (settings, error) = load_raw(r#"{"enabled":true,"later":1}"#);
        assert_eq!(error, None);
        assert_eq!(
            settings,
            AcceptSettings {
                enabled: true,
                ..AcceptSettings::default()
            }
        );
    }
}
