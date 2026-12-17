use super::*;

#[test]
fn sha256_hex_matches_the_known_vector() {
    assert_eq!(
        sha256_hex("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn token_and_code_have_the_documented_lengths() {
    assert_eq!(DeviceToken::generate().unwrap().expose().len(), 43);
    assert_eq!(PairingCode::generate().unwrap().expose().len(), 22);
}

#[test]
fn generated_secrets_differ() {
    let a = DeviceToken::generate().unwrap();
    let b = DeviceToken::generate().unwrap();
    assert_ne!(a.expose(), b.expose());
    let c = PairingCode::generate().unwrap();
    let d = PairingCode::generate().unwrap();
    assert_ne!(c.expose(), d.expose());
}

#[test]
fn secrets_are_url_safe_without_padding() {
    let t = DeviceToken::generate().unwrap();
    assert!(
        t.expose()
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    );
}

#[test]
fn debug_never_prints_the_secret() {
    let t = DeviceToken::generate().unwrap();
    let s = format!("{t:?}");
    assert!(!s.contains(t.expose()), "{s}");
    assert!(s.contains("<redacted>"), "{s}");
    let c = PairingCode::generate().unwrap();
    let s = format!("{c:?}");
    assert!(!s.contains(c.expose()), "{s}");
    assert!(s.contains("<redacted>"), "{s}");
}
