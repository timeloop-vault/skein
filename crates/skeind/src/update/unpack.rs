//! Unpacks a host package into a staging directory (#994). The caller has
//! verified the signature; this is still defensive about what the archive holds.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::EntryType;

/// The most an archive may unpack to.
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;

/// Unpacks `archive` (a `.tar.gz`) into a fresh `staging` and returns
/// `staging/<top_dir>`. On any error `staging` is removed.
pub fn unpack(archive: &[u8], top_dir: &str, staging: &Path) -> Result<PathBuf, String> {
    remove_dir(staging)?;
    let result = unpack_into(archive, top_dir, staging);
    if result.is_err() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot clear {}: {e}", dir.display())),
    }
}

fn unpack_into(archive: &[u8], top_dir: &str, staging: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(staging).map_err(|e| format!("cannot create {}: {e}", staging.display()))?;
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    let mut total: u64 = 0;
    let entries = tar
        .entries()
        .map_err(|e| format!("cannot read the package: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("cannot read the package: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("bad entry path in the package: {e}"))?
            .into_owned();
        check_path(&path, top_dir)?;
        let kind = entry.header().entry_type();
        if !matches!(kind, EntryType::Regular | EntryType::Directory) {
            return Err(format!(
                "the package holds an entry that is not a file or directory: {}",
                path.display()
            ));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED {
            return Err("the package unpacks to more than 512 MiB".to_string());
        }
        let dest = staging.join(&path);
        if kind == EntryType::Directory {
            fs::create_dir_all(&dest)
                .map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
            entry
                .unpack(&dest)
                .map_err(|e| format!("cannot unpack {}: {e}", dest.display()))?;
        }
    }
    drain(tar.into_inner());
    let root = staging.join(top_dir);
    if !root.join("skeind").is_file() {
        return Err("the package has no skeind binary".to_string());
    }
    for dir in ["harness-config", "units"] {
        if !root.join(dir).is_dir() {
            return Err(format!("the package has no {dir} directory"));
        }
    }
    Ok(root)
}

/// Reads the rest of the stream so trailing garbage surfaces no error later.
fn drain<R: Read>(mut r: R) {
    let _ = std::io::copy(&mut r, &mut std::io::sink());
}

/// The path must be relative, free of `..` and under `top_dir`.
fn check_path(path: &Path, top_dir: &str) -> Result<(), String> {
    let bad = || format!("unsafe path in the package: {}", path.display());
    let mut first = true;
    for c in path.components() {
        match c {
            Component::Normal(part) => {
                if first && part != top_dir {
                    return Err(bad());
                }
                first = false;
            }
            _ => return Err(bad()),
        }
    }
    if first { Err(bad()) } else { Ok(()) }
}

#[cfg(test)]
#[path = "unpack_tests.rs"]
pub(crate) mod tests;
