use std::path::{Path, PathBuf};

/// Where skeind listens. Both forms are computed on every OS; a `cfg` picks
/// which one [`Endpoint`] uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// A Windows named pipe, `\\.\pipe\...`.
    Pipe(String),
    /// A Unix domain socket path.
    Socket(PathBuf),
    /// A skeind network listener, reached with a device token (#980).
    Remote(RemoteEndpoint),
}

/// A skeind network listener (TLS + WebSocket), reached with a device token.
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteEndpoint {
    /// `host:port` of the listener (an IP or a host name).
    pub addr: String,
    /// The pinned key: lowercase hex SHA-256 of the daemon certificate's
    /// `SubjectPublicKeyInfo`, as in the pairing string.
    pub key_hash: String,
    /// The device token. Secret: never printed.
    pub token: String,
}

impl std::fmt::Debug for RemoteEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteEndpoint")
            .field("addr", &self.addr)
            .field("key_hash", &self.key_hash)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// FNV-1a 64, hand written so daemon and client always agree.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// `\\.\pipe\<identifier>.skeind.<16 hex>`, the hash over the data dir path.
#[must_use]
pub fn pipe_name(identifier: &str, data_dir: &Path) -> String {
    let h = fnv1a64(data_dir.to_string_lossy().as_bytes());
    format!(r"\\.\pipe\{identifier}.skeind.{h:016x}")
}

/// `<data_dir>/run/skeind.sock`.
#[must_use]
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("run").join("skeind.sock")
}

impl Endpoint {
    /// The endpoint of a build profile's daemon.
    #[must_use]
    pub fn for_profile(identifier: &str, data_dir: &Path) -> Self {
        #[cfg(windows)]
        {
            Self::Pipe(pipe_name(identifier, data_dir))
        }
        #[cfg(not(windows))]
        {
            let _ = identifier;
            Self::Socket(socket_path(data_dir))
        }
    }
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pipe(n) => f.write_str(n),
            Self::Socket(p) => write!(f, "{}", p.display()),
            Self::Remote(r) => write!(f, "wss://{}/ws", r.addr),
        }
    }
}
