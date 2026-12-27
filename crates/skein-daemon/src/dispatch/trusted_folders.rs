//! Skein's own folder-trust record as a list, and removing from it (#1134).
//! A removal only makes Skein ask again: it stops no session and never
//! touches Claude Code's files.
//!
//! A remote client reaches the rows whose stored folder is in its scope
//! (`remote_scope`). The rest are counted, never named, and removing one
//! answers as for a key that is not stored, so it cannot probe for them.
//! Blocking.

use std::path::Path;

use skein_proto::folder_trust::{TrustedFolder, TrustedFolders};

use super::remote_scope::RemoteScope;
use crate::db::{Database, FolderTrustRow};
use crate::structured::brings::plain_chars;

const UNKNOWN_FOLDER: &str = "unknown_folder: no such trusted folder";

fn store_failed(error: &str) -> String {
    format!("store_failed: {error}")
}

/// The stored rows, and which of them the client may reach.
fn rows(
    db: &Database,
    root: Option<&Path>,
    remote: bool,
) -> Result<(Vec<FolderTrustRow>, u32), String> {
    let scope = remote
        .then(|| RemoteScope::load(db, root))
        .transpose()
        .map_err(|e| store_failed(&e))?;
    let mut rows = db.folder_trust_list().map_err(|e| store_failed(&e))?;
    let all = rows.len();
    if let Some(scope) = scope {
        rows.retain(|row| scope.check_scoped(&row.folder).is_ok());
    }
    let hidden = u32::try_from(all - rows.len()).unwrap_or(u32::MAX);
    Ok((rows, hidden))
}

/// The trusted folders the client may see, oldest first.
///
/// # Errors
/// `store_failed: <message>`.
pub(super) fn list(
    db: &Database,
    root: Option<&Path>,
    remote: bool,
) -> Result<TrustedFolders, String> {
    let (rows, hidden) = rows(db, root, remote)?;
    let folders = rows
        .into_iter()
        .map(|row| TrustedFolder {
            key: row.folder_key,
            folder: plain_chars(&row.folder).collect(),
            trusted_at_ms: row.trusted_at_ms,
            origin: row.origin,
        })
        .collect();
    Ok(TrustedFolders { folders, hidden })
}

/// Forget the row stored under `key`, if the client may reach it. `key` is
/// only compared with stored keys, never read as a path.
///
/// # Errors
/// `unknown_folder: <sentence>` or `store_failed: <message>`.
pub(super) fn remove(
    db: &Database,
    root: Option<&Path>,
    remote: bool,
    key: &str,
) -> Result<(), String> {
    let (rows, _) = rows(db, root, remote)?;
    if !rows.iter().any(|row| row.folder_key == key) {
        return Err(UNKNOWN_FOLDER.to_owned());
    }
    if db.folder_trust_delete(key).map_err(|e| store_failed(&e))? {
        Ok(())
    } else {
        Err(UNKNOWN_FOLDER.to_owned())
    }
}
