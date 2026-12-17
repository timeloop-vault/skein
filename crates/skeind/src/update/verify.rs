//! Signature check of a host package (#994). CI signs the archive with
//! `tauri signer sign --app-version`, so the `.sig` file is standard base64 of
//! a minisign signature box (prehashed) whose trusted comment reads
//! `timestamp:<unix>\tfile:<archive name>\tversion:<version>`.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

/// Why a package was refused. Messages are for an operator and carry no key
/// material.
#[derive(Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// This build embeds no public key.
    NoKey,
    /// The embedded public key does not parse.
    BadKey,
    /// The `.sig` file is not a signature in the expected encoding.
    BadSignatureFile,
    /// The signature does not match the package for this key.
    BadSignature,
    /// The signature is valid but names another file.
    WrongFile { found: String },
    /// The signature carries no version.
    NoVersion,
    /// The signature is valid but names another version.
    WrongVersion { found: String },
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKey => f.write_str("this build has no update key; nothing was changed"),
            Self::BadKey => {
                f.write_str("the embedded update key is unreadable; nothing was changed")
            }
            Self::BadSignatureFile => {
                f.write_str("the signature file is not a valid signature; nothing was changed")
            }
            Self::BadSignature => {
                f.write_str("the signature does not match the package; nothing was changed")
            }
            Self::WrongFile { found } => write!(
                f,
                "the signature is for another file ({found}); nothing was changed"
            ),
            Self::NoVersion => f.write_str("the signature names no version; nothing was changed"),
            Self::WrongVersion { found } => write!(
                f,
                "the signature is for version {found}, not the one requested; nothing was changed"
            ),
        }
    }
}

impl std::error::Error for VerifyError {}

/// The value of the `name` field of a tab-separated `name:value` comment.
fn field<'a>(comment: &'a str, name: &str) -> Option<&'a str> {
    comment
        .split('\t')
        .filter_map(|part| part.split_once(':'))
        .find_map(|(k, v)| (k == name).then_some(v))
}

/// Accepts `archive` only when `sig_file` is a valid prehashed signature of it
/// by `pubkey_b64` whose authenticated comment names exactly `expected_file`
/// and `expected_version`. Order: key, signature file, signature, then the
/// comment, which is read only after the signature verified.
pub fn verify_package(
    pubkey_b64: &str,
    archive: &[u8],
    sig_file: &[u8],
    expected_file: &str,
    expected_version: &str,
) -> Result<(), VerifyError> {
    if pubkey_b64.trim().is_empty() {
        return Err(VerifyError::NoKey);
    }
    let key = STANDARD
        .decode(pubkey_b64.trim())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|text| PublicKey::decode(&text).ok())
        .ok_or(VerifyError::BadKey)?;
    let sig = std::str::from_utf8(sig_file.trim_ascii())
        .ok()
        .and_then(|text| STANDARD.decode(text).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|text| Signature::decode(&text).ok())
        .ok_or(VerifyError::BadSignatureFile)?;
    key.verify(archive, &sig, false)
        .map_err(|_| VerifyError::BadSignature)?;

    let comment = sig.trusted_comment();
    match field(comment, "file") {
        Some(f) if f == expected_file => {}
        other => {
            return Err(VerifyError::WrongFile {
                found: other.unwrap_or_default().to_string(),
            });
        }
    }
    match field(comment, "version") {
        None => Err(VerifyError::NoVersion),
        Some(v) if v == expected_version => Ok(()),
        Some(v) => Err(VerifyError::WrongVersion {
            found: v.to_string(),
        }),
    }
}

#[cfg(test)]
#[path = "verify_tests.rs"]
pub(crate) mod tests;
