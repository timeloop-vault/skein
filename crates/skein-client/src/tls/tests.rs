use std::sync::Arc;
use std::sync::atomic::Ordering;

use rcgen::{
    CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData,
    date_time_ymd,
};
use rustls::ServerConfig;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls_pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use tokio_rustls::TlsAcceptor;

use super::{KeyPin, pinned, server_name, spki_hash};

pub(crate) fn key() -> KeyPair {
    KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap()
}

pub(crate) fn cert_for(
    key: &KeyPair,
    name: &str,
    from: (i32, u8, u8),
    to: (i32, u8, u8),
) -> CertificateDer<'static> {
    let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, name);
    params.distinguished_name = dn;
    params.not_before = date_time_ymd(from.0, from.1, from.2);
    params.not_after = date_time_ymd(to.0, to.1, to.2);
    params.self_signed(key).unwrap().der().clone()
}

pub(crate) fn pin_of(key: &KeyPair) -> KeyPin {
    let hash = ring::digest::digest(&ring::digest::SHA256, &key.subject_public_key_info());
    let hex: String = hash.as_ref().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        write!(s, "{b:02x}").unwrap();
        s
    });
    KeyPin::parse(&hex).unwrap()
}

/// Serves `cert` signing with `signer`, bypassing rustls's cert/key check.
#[derive(Debug)]
struct Fixed(Arc<CertifiedKey>);

impl ResolvesServerCert for Fixed {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}

pub(crate) fn acceptor(cert: CertificateDer<'static>, signer: &KeyPair) -> TlsAcceptor {
    acceptor_with(cert, signer, rustls::ALL_VERSIONS)
}

/// An acceptor that only speaks TLS 1.2, so `verify_tls12_signature` runs.
fn acceptor_tls12(cert: CertificateDer<'static>, signer: &KeyPair) -> TlsAcceptor {
    acceptor_with(cert, signer, &[&rustls::version::TLS12])
}

fn acceptor_with(
    cert: CertificateDer<'static>,
    signer: &KeyPair,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> TlsAcceptor {
    let der = PrivatePkcs8KeyDer::from(signer.serialize_der());
    let signing = rustls::crypto::ring::sign::any_supported_type(&der.into()).unwrap();
    let certified = CertifiedKey::new(vec![cert], signing);
    let provider = super::ring_provider();
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Fixed(Arc::new(certified))));
    TlsAcceptor::from(Arc::new(config))
}

/// A handshake over a duplex pipe; true when the client side succeeded.
async fn handshake(pin: KeyPin, server: TlsAcceptor) -> (bool, bool) {
    let tls = pinned(pin).unwrap();
    let (c, s) = tokio::io::duplex(64 * 1024);
    let (client, _server) = tokio::join!(tls.connector.connect(server_name(), c), server.accept(s));
    (client.is_ok(), tls.mismatch.load(Ordering::SeqCst))
}

#[tokio::test]
async fn the_pinned_key_is_accepted() {
    let k = key();
    let cert = cert_for(&k, "skeind", (2020, 1, 1), (2120, 1, 1));
    assert_eq!(
        handshake(pin_of(&k), acceptor(cert, &k)).await,
        (true, false)
    );
}

#[tokio::test]
async fn another_key_is_refused_and_flagged() {
    let (a, b) = (key(), key());
    let cert = cert_for(&a, "skeind", (2020, 1, 1), (2120, 1, 1));
    assert_eq!(
        handshake(pin_of(&b), acceptor(cert, &a)).await,
        (false, true)
    );
}

#[tokio::test]
async fn the_key_is_pinned_not_the_certificate() {
    let k = key();
    for (name, from, to) in [
        ("other.example", (2021, 3, 3), (2090, 1, 1)),
        ("expired.example", (2000, 1, 1), (2001, 1, 1)),
        ("future.example", (2999, 1, 1), (3000, 1, 1)),
    ] {
        let cert = cert_for(&k, name, from, to);
        assert_eq!(
            handshake(pin_of(&k), acceptor(cert, &k)).await,
            (true, false),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_server_without_the_private_key_is_refused() {
    let (a, b) = (key(), key());
    // The pinned key's certificate, signed for with another key.
    let cert = cert_for(&a, "skeind", (2020, 1, 1), (2120, 1, 1));
    let (ok, mismatch) = handshake(pin_of(&a), acceptor(cert, &b)).await;
    assert!(!ok);
    assert!(!mismatch, "the key matched; the signature is what failed");
}

#[tokio::test]
async fn tls12_the_pinned_key_is_accepted() {
    let k = key();
    let cert = cert_for(&k, "skeind", (2020, 1, 1), (2120, 1, 1));
    assert_eq!(
        handshake(pin_of(&k), acceptor_tls12(cert, &k)).await,
        (true, false)
    );
}

#[tokio::test]
async fn tls12_a_server_without_the_private_key_is_refused() {
    let (a, b) = (key(), key());
    let cert = cert_for(&a, "skeind", (2020, 1, 1), (2120, 1, 1));
    let (ok, mismatch) = handshake(pin_of(&a), acceptor_tls12(cert, &b)).await;
    assert!(!ok);
    assert!(!mismatch, "the key matched; the signature is what failed");
}

#[test]
fn parse_accepts_only_lowercase_hex_of_64() {
    let ok = "0123456789abcdef".repeat(4);
    assert!(KeyPin::parse(&ok).is_some());
    assert!(KeyPin::parse(&ok.to_uppercase()).is_none());
    assert!(KeyPin::parse(&ok[..63]).is_none());
    assert!(KeyPin::parse(&format!("{ok}0")).is_none());
    assert!(KeyPin::parse(&format!("{}g", &ok[..63])).is_none());
    assert!(KeyPin::parse("").is_none());
}

#[test]
fn the_hash_is_of_the_spki_rcgen_reports() {
    let k = key();
    let cert = cert_for(&k, "skeind", (2020, 1, 1), (2120, 1, 1));
    let want = ring::digest::digest(&ring::digest::SHA256, &k.subject_public_key_info());
    assert_eq!(spki_hash(&cert).unwrap().as_slice(), want.as_ref());
}
