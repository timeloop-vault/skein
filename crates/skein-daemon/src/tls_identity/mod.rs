//! The daemon's TLS identity (#977): an ECDSA P-256 key pair and a
//! self-signed certificate kept in `<data_dir>/tls/`, the same ones on every
//! start. A paired device pins the SHA-256 of the certificate's public key
//! (SPKI) and ignores the name and the dates, so what must never change is
//! the KEY: a new key means every device has to pair again.
//!
//! Rules this module keeps (see docs/skeind-p3-design.md, D2):
//! - the private key file is created owner-only (Unix mode 0600 in a 0700
//!   directory, Windows a protected DACL for the current user), at creation,
//!   never created wide and tightened after;
//! - an existing key is never replaced: unreadable or unparseable is an
//!   error, not a reason to mint a new one;
//! - a key file that is not owner-only is refused on load;
//! - key material is never logged and is not printed by `Debug`.
//!
//! A cloned data folder carries the key, so the clone IS the same daemon to
//! every device (design, "TLS, cloned data folder"); nothing here detects it.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use rcgen::{
    CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData,
    date_time_ymd,
};
use ring::digest;
use rustls_pki_types::{CertificateDer, pem::PemObject};
use webpki::EndEntityCert;

#[cfg(test)]
mod tests;

/// The directory under the data dir.
pub const TLS_DIR: &str = "tls";
/// The PKCS#8 private key, PEM.
pub const KEY_FILE: &str = "skeind-key.pem";
/// The self-signed certificate, PEM.
pub const CERT_FILE: &str = "skeind-cert.pem";

/// Serializes `load_or_create` within the process.
static LOAD_LOCK: Mutex<()> = Mutex::new(());

/// The certificate's one name; clients pin the key and ignore it.
const CERT_NAME: &str = "skeind";

/// The daemon's key pair and certificate.
pub struct TlsIdentity {
    key_pem: String,
    cert_pem: String,
    spki_sha256_hex: String,
}

impl fmt::Debug for TlsIdentity {
    /// Names the public hash only; the key PEM is never printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsIdentity")
            .field("spki_sha256_hex", &self.spki_sha256_hex)
            .field("private_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl TlsIdentity {
    /// Loads the identity in `<data_dir>/tls/`, creating what is missing: a
    /// new key and certificate when there is no key; a new certificate from
    /// the SAME key when only the certificate is missing.
    ///
    /// # Errors
    /// - `PermissionDenied`: the key file is readable by someone besides the
    ///   owner. Fix its permissions (or delete it and pair devices again).
    /// - `InvalidData`: the key file does not hold a private key, or the
    ///   certificate does not belong to it. Nothing is overwritten.
    /// - Any other I/O error from the directory or files.
    ///
    /// The whole call runs under one process-wide lock, so two concurrent
    /// callers on a fresh data dir cannot each generate a key. Exclusion
    /// between processes comes from the skeind instance lock, not from here.
    pub fn load_or_create(data_dir: &Path) -> io::Result<Self> {
        // parking_lot does not poison: a panicked holder leaves nothing to
        // handle, and the files are checked afresh below.
        let _guard = LOAD_LOCK.lock();
        Self::load_or_create_locked(data_dir)
    }

    fn load_or_create_locked(data_dir: &Path) -> io::Result<Self> {
        let dir = data_dir.join(TLS_DIR);
        create_private_dir(&dir)?;
        let key_path = dir.join(KEY_FILE);
        let cert_path = dir.join(CERT_FILE);

        match fs::read_to_string(&key_path) {
            Ok(key_pem) => {
                ensure_owner_only(&key_path)?;
                let key = parse_key(&key_pem, &key_path)?;
                let spki = key.subject_public_key_info();
                match fs::read_to_string(&cert_path) {
                    Ok(cert_pem) => {
                        let cert_spki = cert_spki(&cert_pem).map_err(|e| {
                            invalid(format!(
                                "{} is not a usable certificate ({e}); delete it to issue a new one from the existing key {}",
                                cert_path.display(),
                                key_path.display()
                            ))
                        })?;
                        if cert_spki != spki {
                            return Err(invalid(format!(
                                "{} does not belong to the private key {}; nothing was changed. Delete the certificate to issue a new one from this key, or restore the matching pair",
                                cert_path.display(),
                                key_path.display()
                            )));
                        }
                        Ok(Self::new(key_pem, cert_pem, &spki))
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        let cert_pem = issue_certificate(&key)?;
                        write_public_file(&cert_path, &cert_pem)?;
                        tracing::info!("tls: issued a new certificate from the existing key");
                        Ok(Self::new(key_pem, cert_pem, &spki))
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(other)?;
                let key_pem = key.serialize_pem();
                let cert_pem = issue_certificate(&key)?;
                write_private_file(&key_path, &key_pem)?;
                // A certificate left without its key is useless; replace it.
                write_public_file(&cert_path, &cert_pem)?;
                tracing::info!("tls: created a new key pair and certificate");
                Ok(Self::new(key_pem, cert_pem, &key.subject_public_key_info()))
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Err(invalid(format!(
                "{} is not valid UTF-8 text, so it is not a PEM private key; fix or delete it (a new key means every device must pair again)",
                key_path.display()
            ))),
            Err(e) => Err(e),
        }
    }

    fn new(key_pem: String, cert_pem: String, spki: &[u8]) -> Self {
        Self {
            key_pem,
            cert_pem,
            spki_sha256_hex: hex(digest::digest(&digest::SHA256, spki).as_ref()),
        }
    }

    /// Lowercase hex SHA-256 of the certificate's DER `SubjectPublicKeyInfo`:
    /// the value a device pins.
    #[must_use]
    pub fn spki_sha256_hex(&self) -> &str {
        &self.spki_sha256_hex
    }

    /// The certificate, PEM. Public.
    #[must_use]
    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    /// The PKCS#8 PRIVATE KEY, PEM. Secret: hand it only to the TLS
    /// listener, never log or send it.
    #[must_use]
    pub fn secret_private_key_pem(&self) -> &str {
        &self.key_pem
    }
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn other(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(e)
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn parse_key(pem: &str, path: &Path) -> io::Result<KeyPair> {
    // The rcgen error text can echo parse detail, never the key; keep it out
    // anyway and name the file.
    KeyPair::from_pem(pem).map_err(|_| {
        invalid(format!(
            "{} does not hold a PKCS#8 private key in PEM; fix or delete it (a new key means every device must pair again)",
            path.display()
        ))
    })
}

/// The DER `SubjectPublicKeyInfo` of the first certificate in `pem`, read with
/// webpki (not rcgen, which made it).
fn cert_spki(pem: &str) -> Result<Vec<u8>, String> {
    let der = CertificateDer::from_pem_slice(pem.as_bytes()).map_err(|e| e.to_string())?;
    let cert = EndEntityCert::try_from(&der).map_err(|e| e.to_string())?;
    Ok(cert.subject_public_key_info().as_ref().to_vec())
}

fn issue_certificate(key: &KeyPair) -> io::Result<String> {
    let mut params = CertificateParams::new(vec![CERT_NAME.to_owned()]).map_err(other)?;
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, CERT_NAME);
    params.distinguished_name = name;
    // Decades: the client pins the key and ignores the dates.
    params.not_before = date_time_ymd(2020, 1, 1);
    params.not_after = date_time_ymd(2120, 1, 1);
    let cert = params.self_signed(key).map_err(other)?;
    Ok(cert.pem())
}

/// The temp file beside `path`, removed first if a crash left one behind.
fn fresh_temp(path: &Path) -> io::Result<PathBuf> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    match fs::remove_file(&tmp) {
        Ok(()) => Ok(tmp),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(tmp),
        Err(e) => Err(e),
    }
}

/// Writes the certificate: temp file, then rename (replacing a stale one).
fn write_public_file(path: &Path, text: &str) -> io::Result<()> {
    let tmp = fresh_temp(path)?;
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// Writes the key: an owner-only temp file in the same directory (owner-only
/// from its creation), synced, then renamed into place. A rename keeps the
/// file's own security descriptor / mode, so the final file is owner-only too.
/// Refuses when the key path appeared meanwhile: an existing key is never
/// replaced.
fn write_private_file(path: &Path, text: &str) -> io::Result<()> {
    let tmp = fresh_temp(path)?;
    let mut file = create_private_file(&tmp)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    // The instance lock keeps two daemons out; this narrows the window for
    // anything else. (std's rename replaces on both OSes.)
    if path.exists() {
        let _ = fs::remove_file(&tmp);
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "{} appeared while it was being created; not replacing it",
                path.display()
            ),
        ));
    }
    fs::rename(&tmp, path)
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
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

#[cfg(windows)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    // The key FILE carries the restriction on Windows; the folder inherits.
    fs::create_dir_all(dir)
}

#[cfg(unix)]
fn create_private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(windows)]
fn create_private_file(path: &Path) -> io::Result<File> {
    skein_pipe::create_owner_only_file(path)
}

#[cfg(unix)]
#[allow(
    clippy::verbose_bit_mask,
    reason = "the octal mask reads as the group and other permission bits; trailing_zeros would hide that"
)]
fn ensure_owner_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "the private key {} is accessible to other users (mode {:o}); run `chmod 600` on it",
            path.display(),
            mode & 0o777
        ),
    ))
}

#[cfg(windows)]
fn ensure_owner_only(path: &Path) -> io::Result<()> {
    if skein_pipe::file_is_owner_only(path)? {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "the private key {} is accessible to other accounts; remove every access entry but your own (and inheritance) from its security settings",
            path.display()
        ),
    ))
}
