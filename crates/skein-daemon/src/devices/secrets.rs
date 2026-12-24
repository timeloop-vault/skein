//! Secret material of the device pairing (#977): random bytes from the OS
//! CSPRNG, SHA-256, and the two secret newtypes. Nothing here logs.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};

/// Bytes of a device token (256 bits).
pub const TOKEN_BYTES: usize = 32;
/// Bytes of a pairing code (128 bits).
pub const CODE_BYTES: usize = 16;

/// `N` bytes from the OS CSPRNG. A failing RNG is an error, never a fallback.
pub fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    SystemRandom::new()
        .fill(&mut buf)
        .map_err(|_| "random source failed".to_string())?;
    Ok(buf)
}

/// SHA-256 of `bytes`.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let d = digest(&SHA256, bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

/// SHA-256 of `s`, lowercase hex.
pub fn sha256_hex(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in sha256(s.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// base64url without padding.
pub fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A device token: 32 random bytes, 43 chars. The plaintext lives only in the
/// value a mint returns.
pub struct DeviceToken(String);

impl DeviceToken {
    pub fn generate() -> Result<Self, String> {
        Ok(Self(encode(&random_bytes::<TOKEN_BYTES>()?)))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DeviceToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceToken(<redacted>)")
    }
}

/// A peer credential's token (#1108): the same shape as a device token, a
/// type of its own so one is never passed for the other.
pub struct PeerToken(String);

impl PeerToken {
    pub fn generate() -> Result<Self, String> {
        Ok(Self(encode(&random_bytes::<TOKEN_BYTES>()?)))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PeerToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PeerToken(<redacted>)")
    }
}

/// A pairing code: 16 random bytes, 22 chars.
pub struct PairingCode(String);

impl PairingCode {
    pub fn generate() -> Result<Self, String> {
        Ok(Self(encode(&random_bytes::<CODE_BYTES>()?)))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingCode(<redacted>)")
    }
}

#[cfg(test)]
mod tests;
