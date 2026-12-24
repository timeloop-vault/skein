//! Files only the owner can read, for the secrets the daemon keeps on disk:
//! the TLS key (`tls_identity`) and the peer link files (`peer_link`). Unix
//! mode 0600 in a 0700 directory, Windows a protected DACL for the current
//! user, at creation: never created wide and tightened after.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// The temp file beside `path`, removed first if a crash left one behind.
pub(crate) fn fresh_temp(path: &Path) -> io::Result<PathBuf> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    match fs::remove_file(&tmp) {
        Ok(()) => Ok(tmp),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(tmp),
        Err(e) => Err(e),
    }
}

/// Creates `dir` (and parents), tightening an existing one to 0700.
#[cfg(unix)]
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if dir.exists() {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    } else {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
}

/// Creates `dir` (and parents).
#[cfg(windows)]
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    // The secret FILE carries the restriction on Windows; the folder inherits.
    fs::create_dir_all(dir)
}

/// A new owner-only file, opened for writing. Fails when `path` exists.
#[cfg(unix)]
pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// A new owner-only file, opened for writing. Fails when `path` exists.
#[cfg(windows)]
pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    skein_pipe::create_owner_only_file(path)
}

/// `PermissionDenied` when someone besides the owner can reach `path`. `what`
/// names the file in the message ("the private key").
#[cfg(unix)]
#[allow(
    clippy::verbose_bit_mask,
    reason = "the octal mask reads as the group and other permission bits; trailing_zeros would hide that"
)]
pub(crate) fn ensure_owner_only(path: &Path, what: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{what} {} is accessible to other users (mode {:o}); run `chmod 600` on it",
            path.display(),
            mode & 0o777
        ),
    ))
}

/// `PermissionDenied` when someone besides the owner can reach `path`. `what`
/// names the file in the message ("the private key").
#[cfg(windows)]
pub(crate) fn ensure_owner_only(path: &Path, what: &str) -> io::Result<()> {
    if skein_pipe::file_is_owner_only(path)? {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{what} {} is accessible to other accounts; remove every access entry but your own (and inheritance) from its security settings",
            path.display()
        ),
    ))
}
