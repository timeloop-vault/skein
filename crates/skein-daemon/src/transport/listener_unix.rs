//! The Unix half of the socket server: a domain socket in a 0700 directory,
//! the socket itself 0600. Permissions are the only authentication (D7).
//!
//! The socket's parent must be a directory named `run` (the shape
//! `skein_proto::wire::endpoint::socket_path` makes): it is created 0700 or
//! tightened to 0700, so any other parent is refused rather than chmod'ed.

use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use skein_proto::wire::Endpoint;
use tokio::net::{UnixListener, UnixStream};

use super::listener::wrong_endpoint;

pub(super) struct Bound {
    listener: UnixListener,
    path: PathBuf,
}

impl Bound {
    pub(super) fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        let Endpoint::Socket(path) = endpoint else {
            return Err(wrong_endpoint(endpoint));
        };
        let dir = path
            .parent()
            .filter(|d| d.file_name().is_some_and(|n| n == "run"))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "the socket {} must live in a directory named `run`, which skeind owns and sets to 0700",
                        path.display()
                    ),
                )
            })?;
        if dir.exists() {
            fs::set_permissions(dir, Permissions::from_mode(0o700))?;
        } else {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        remove_stale(path)?;
        let listener = UnixListener::bind(path).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!(
                    "cannot bind the socket {}; the path may be too long for a unix socket: {e}",
                    path.display()
                ),
            )
        })?;
        fs::set_permissions(path, Permissions::from_mode(0o600))?;
        Ok(Self {
            listener,
            path: path.clone(),
        })
    }

    /// Stops listening and removes the socket file, so a later client finds
    /// nothing there rather than a dead socket.
    pub(super) fn close(self) {
        drop(self.listener);
        if let Err(e) = fs::remove_file(&self.path) {
            tracing::debug!(error = %e, "could not remove the socket file");
        }
    }

    pub(super) async fn accept(&mut self) -> io::Result<UnixStream> {
        let (stream, _addr) = self.listener.accept().await?;
        Ok(stream)
    }
}

/// Removes a leftover socket file, unless something still listens on it
/// (another daemon owns it) or it is not a socket at all.
fn remove_stale(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !meta.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists and is not a socket", path.display()),
        ));
    }
    if std::os::unix::net::UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("another skeind already listens on {}", path.display()),
        ));
    }
    fs::remove_file(path)
}
