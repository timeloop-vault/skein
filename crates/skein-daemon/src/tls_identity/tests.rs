use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use ring::digest;

use super::{CERT_FILE, KEY_FILE, TLS_DIR, TlsIdentity};

fn key_path(data: &Path) -> PathBuf {
    data.join(TLS_DIR).join(KEY_FILE)
}

fn cert_path(data: &Path) -> PathBuf {
    data.join(TLS_DIR).join(CERT_FILE)
}

fn pem_body_der(pem: &str) -> Vec<u8> {
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    digest::digest(&digest::SHA256, bytes)
        .as_ref()
        .iter()
        .fold(String::new(), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        })
}

#[cfg(unix)]
fn assert_owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "{}", path.display());
}

#[cfg(windows)]
fn assert_owner_only(path: &Path) {
    assert!(
        skein_pipe::file_is_owner_only(path).unwrap(),
        "{}",
        path.display()
    );
}

/// Replaces the key file by a normally created one (inherited, wider access)
/// with the same bytes.
fn loosen(path: &Path) {
    let bytes = fs::read(path).unwrap();
    fs::remove_file(path).unwrap();
    fs::write(path, &bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
}

#[test]
fn the_first_call_creates_both_files_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let id = TlsIdentity::load_or_create(dir.path()).unwrap();
    assert!(key_path(dir.path()).is_file());
    assert!(cert_path(dir.path()).is_file());
    assert_owner_only(&key_path(dir.path()));
    assert_eq!(id.spki_sha256_hex().len(), 64);
    assert!(id.secret_private_key_pem().contains("PRIVATE KEY"));
    assert!(id.cert_pem().contains("BEGIN CERTIFICATE"));
    assert!(!dir.path().join(TLS_DIR).join("skeind-key.pem.tmp").exists());
}

#[cfg(unix)]
#[test]
fn the_tls_dir_is_0700() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    let mode = fs::metadata(dir.path().join(TLS_DIR))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn concurrent_first_use_yields_one_identity() {
    use std::sync::{Arc, Barrier};
    const N: usize = 8;
    let dir = tempfile::tempdir().unwrap();
    let barrier = Arc::new(Barrier::new(N));
    let handles: Vec<_> = (0..N)
        .map(|_| {
            let (path, barrier) = (dir.path().to_path_buf(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                TlsIdentity::load_or_create(&path)
                    .unwrap()
                    .spki_sha256_hex()
                    .to_owned()
            })
        })
        .collect();
    let hashes: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(hashes.iter().all(|h| *h == hashes[0]), "{hashes:?}");
    let later = TlsIdentity::load_or_create(dir.path()).unwrap();
    assert_eq!(later.spki_sha256_hex(), hashes[0]);
}

#[cfg(unix)]
#[test]
fn a_loose_tls_dir_is_tightened_to_0700() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let tls = dir.path().join(TLS_DIR);
    fs::create_dir_all(&tls).unwrap();
    fs::set_permissions(&tls, fs::Permissions::from_mode(0o777)).unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    let mode = fs::metadata(&tls).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn the_key_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let first = TlsIdentity::load_or_create(dir.path()).unwrap();
    let key_before = fs::read(key_path(dir.path())).unwrap();
    let cert_before = fs::read(cert_path(dir.path())).unwrap();
    let second = TlsIdentity::load_or_create(dir.path()).unwrap();
    assert_eq!(first.spki_sha256_hex(), second.spki_sha256_hex());
    assert_eq!(fs::read(key_path(dir.path())).unwrap(), key_before);
    assert_eq!(fs::read(cert_path(dir.path())).unwrap(), cert_before);
    assert_eq!(
        first.secret_private_key_pem(),
        second.secret_private_key_pem()
    );
}

#[test]
fn the_hash_matches_an_independent_parse_of_the_certificate() {
    let dir = tempfile::tempdir().unwrap();
    let id = TlsIdentity::load_or_create(dir.path()).unwrap();
    let der = pem_body_der(&fs::read_to_string(cert_path(dir.path())).unwrap());
    let (rest, cert) = x509_parser::parse_x509_certificate(&der).unwrap();
    assert_eq!(rest.len(), 0);
    assert_eq!(
        cert.subject().to_string(),
        "CN=skeind",
        "the subject is CN=skeind"
    );
    let spki = cert.tbs_certificate.subject_pki.raw;
    assert_eq!(id.spki_sha256_hex(), sha256_hex(spki));
}

#[test]
fn deleting_the_certificate_reissues_it_from_the_same_key() {
    let dir = tempfile::tempdir().unwrap();
    let first = TlsIdentity::load_or_create(dir.path()).unwrap();
    let key_before = fs::read(key_path(dir.path())).unwrap();
    fs::remove_file(cert_path(dir.path())).unwrap();
    let second = TlsIdentity::load_or_create(dir.path()).unwrap();
    assert!(cert_path(dir.path()).is_file());
    assert_eq!(first.spki_sha256_hex(), second.spki_sha256_hex());
    assert_eq!(fs::read(key_path(dir.path())).unwrap(), key_before);
    // And the reissued certificate loads on the next start.
    assert_eq!(
        TlsIdentity::load_or_create(dir.path())
            .unwrap()
            .spki_sha256_hex(),
        first.spki_sha256_hex()
    );
}

#[test]
fn a_certificate_without_a_key_is_replaced_by_a_new_pair() {
    let dir = tempfile::tempdir().unwrap();
    let first = TlsIdentity::load_or_create(dir.path()).unwrap();
    fs::remove_file(key_path(dir.path())).unwrap();
    let second = TlsIdentity::load_or_create(dir.path()).unwrap();
    assert_ne!(first.spki_sha256_hex(), second.spki_sha256_hex());
    assert_owner_only(&key_path(dir.path()));
    // The pair on disk is consistent: a further load succeeds, same hash.
    assert_eq!(
        TlsIdentity::load_or_create(dir.path())
            .unwrap()
            .spki_sha256_hex(),
        second.spki_sha256_hex()
    );
}

#[test]
fn a_garbage_key_is_an_error_and_is_left_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    let path = key_path(dir.path());
    let cert_before = fs::read(cert_path(dir.path())).unwrap();
    for garbage in [&b"not a key"[..], &[0xff, 0xfe, 0x00, 0x9f][..], &b""[..]] {
        fs::write(&path, garbage).unwrap();
        let err = TlsIdentity::load_or_create(dir.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
        assert!(err.to_string().contains(KEY_FILE), "{err}");
        assert_eq!(fs::read(&path).unwrap(), garbage);
        assert_eq!(fs::read(cert_path(dir.path())).unwrap(), cert_before);
    }
}

#[test]
fn a_certificate_of_another_key_is_an_error_and_changes_nothing() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    TlsIdentity::load_or_create(a.path()).unwrap();
    TlsIdentity::load_or_create(b.path()).unwrap();
    fs::copy(cert_path(b.path()), cert_path(a.path())).unwrap();
    let key_before = fs::read(key_path(a.path())).unwrap();
    let cert_before = fs::read(cert_path(a.path())).unwrap();
    let err = TlsIdentity::load_or_create(a.path()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains(CERT_FILE), "{err}");
    assert_eq!(fs::read(key_path(a.path())).unwrap(), key_before);
    assert_eq!(fs::read(cert_path(a.path())).unwrap(), cert_before);
}

#[test]
fn a_garbage_certificate_is_an_error_and_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    fs::write(cert_path(dir.path()), "junk").unwrap();
    let err = TlsIdentity::load_or_create(dir.path()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert_eq!(fs::read_to_string(cert_path(dir.path())).unwrap(), "junk");
}

#[test]
fn another_data_dir_gets_a_different_hash() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    assert_ne!(
        TlsIdentity::load_or_create(a.path())
            .unwrap()
            .spki_sha256_hex(),
        TlsIdentity::load_or_create(b.path())
            .unwrap()
            .spki_sha256_hex()
    );
}

#[test]
fn a_key_file_with_loosened_permissions_is_refused_and_not_touched() {
    let dir = tempfile::tempdir().unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    let path = key_path(dir.path());
    loosen(&path);
    let bytes = fs::read(&path).unwrap();
    let err = TlsIdentity::load_or_create(dir.path()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
    assert!(err.to_string().contains(KEY_FILE), "{err}");
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_leftover_temp_file_from_a_crash_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join(TLS_DIR)).unwrap();
    let tmp = dir.path().join(TLS_DIR).join("skeind-key.pem.tmp");
    fs::write(&tmp, "stale").unwrap();
    TlsIdentity::load_or_create(dir.path()).unwrap();
    assert!(!tmp.exists());
    assert_owner_only(&key_path(dir.path()));
}

#[test]
fn debug_does_not_print_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let id = TlsIdentity::load_or_create(dir.path()).unwrap();
    let body: String = id
        .secret_private_key_pem()
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();
    assert!(body.len() > 40);
    let shown = format!("{id:?} {id:#?}");
    assert!(!shown.contains(&body[..40]), "{shown}");
    assert!(!shown.contains("PRIVATE KEY"), "{shown}");
    assert!(shown.contains(id.spki_sha256_hex()));
}
