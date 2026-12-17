use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign::{KeyAlgorithm, KeyPair};

use super::{VerifyError, verify_package};

const FILE: &str = "skeind-1.2.3-linux-x64.tar.gz";
const DATA: &[u8] = b"pretend this is a tarball";

pub(crate) fn keypair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

/// The embedded-key form: base64 of the `.pub` text.
pub(crate) fn pub_b64(kp: &KeyPair) -> String {
    STANDARD.encode(kp.pk.to_box().unwrap().into_string())
}

/// The `.sig` file form: base64 of the signature box text.
pub(crate) fn sign(kp: &KeyPair, data: &[u8], comment: &str) -> Vec<u8> {
    let sig = minisign::sign(
        Some(&kp.pk),
        &kp.sk,
        Cursor::new(data),
        Some(comment),
        Some("signature from tauri secret key"),
    )
    .unwrap();
    STANDARD.encode(sig.to_string()).into_bytes()
}

fn comment(file: &str, version: &str) -> String {
    format!("timestamp:1700000000\tfile:{file}\tversion:{version}")
}

#[test]
fn accepts_a_correctly_signed_package() {
    let kp = keypair();
    let sig = sign(&kp, DATA, &comment(FILE, "1.2.3"));
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, &sig, FILE, "1.2.3"),
        Ok(())
    );
    // A trailing newline in the .sig file is tolerated.
    let mut with_nl = sig;
    with_nl.extend_from_slice(b"\r\n");
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, &with_nl, FILE, "1.2.3"),
        Ok(())
    );
}

#[test]
fn refuses_a_tampered_archive() {
    let kp = keypair();
    let sig = sign(&kp, DATA, &comment(FILE, "1.2.3"));
    let mut bad = DATA.to_vec();
    bad[0] ^= 1;
    assert_eq!(
        verify_package(&pub_b64(&kp), &bad, &sig, FILE, "1.2.3"),
        Err(VerifyError::BadSignature)
    );
}

#[test]
fn refuses_a_signature_by_another_key() {
    let (ours, theirs) = (keypair(), keypair());
    let sig = sign(&theirs, DATA, &comment(FILE, "1.2.3"));
    assert_eq!(
        verify_package(&pub_b64(&ours), DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::BadSignature)
    );
}

#[test]
fn refuses_another_file() {
    let kp = keypair();
    let sig = sign(
        &kp,
        DATA,
        &comment("skeind-1.2.3-macos-arm64.tar.gz", "1.2.3"),
    );
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::WrongFile {
            found: "skeind-1.2.3-macos-arm64.tar.gz".into()
        })
    );
}

#[test]
fn refuses_another_version() {
    let kp = keypair();
    let sig = sign(&kp, DATA, &comment(FILE, "1.2.2"));
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::WrongVersion {
            found: "1.2.2".into()
        })
    );
}

#[test]
fn refuses_a_comment_with_no_version() {
    let kp = keypair();
    let sig = sign(&kp, DATA, &format!("timestamp:1700000000\tfile:{FILE}"));
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::NoVersion)
    );
}

#[test]
fn refuses_garbage() {
    let kp = keypair();
    assert_eq!(
        verify_package(&pub_b64(&kp), DATA, b"not a signature", FILE, "1.2.3"),
        Err(VerifyError::BadSignatureFile)
    );
    let sig = sign(&kp, DATA, &comment(FILE, "1.2.3"));
    assert_eq!(
        verify_package("bm90IGEga2V5", DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::BadKey)
    );
    assert_eq!(
        verify_package("!!!", DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::BadKey)
    );
}

#[test]
fn an_empty_key_is_no_key() {
    let kp = keypair();
    let sig = sign(&kp, DATA, &comment(FILE, "1.2.3"));
    assert_eq!(
        verify_package("", DATA, &sig, FILE, "1.2.3"),
        Err(VerifyError::NoKey)
    );
}

#[test]
fn the_embedded_key_parses_and_matches_the_app_config() {
    let bytes = STANDARD.decode(crate::update::PUBKEY).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    minisign_verify::PublicKey::decode(&text).unwrap();
    if option_env!("SKEIN_BUILD_UPDATE_PUBKEY").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let conf = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../app/src-tauri/tauri.conf.json"
    );
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(conf).unwrap()).unwrap();
    assert_eq!(
        v["plugins"]["updater"]["pubkey"].as_str().unwrap(),
        crate::update::PUBKEY
    );
}
