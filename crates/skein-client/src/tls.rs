//! A rustls client config that trusts exactly one public key (#980, design D2).
//!
//! The daemon's certificate is self-signed and long-lived; a device pins the
//! SHA-256 of its `SubjectPublicKeyInfo` (the value in the pairing string) and
//! nothing else. The verifier ignores the server name, the validity dates and
//! any chain, but still checks the handshake signature against the presented
//! key, which is what proves the peer holds the matching private key.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::TlsConnector;
use webpki::EndEntityCert;

const HASH_LEN: usize = 32;

/// The SHA-256 of a daemon certificate's DER `SubjectPublicKeyInfo`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct KeyPin([u8; HASH_LEN]);

impl KeyPin {
    /// Exactly 64 lowercase hex characters, as in the pairing string.
    pub(crate) fn parse(hex: &str) -> Option<Self> {
        if hex.len() != HASH_LEN * 2 {
            return None;
        }
        let mut out = [0u8; HASH_LEN];
        for (byte, pair) in out.iter_mut().zip(hex.as_bytes().chunks(2)) {
            *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Some(Self(out))
    }
}

fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// A connector that accepts only the pinned key, and the flag its verifier
/// sets when it refused a certificate because the key was not the pin.
pub(crate) struct PinnedTls {
    pub connector: TlsConnector,
    pub mismatch: Arc<AtomicBool>,
}

/// The fixed name `skeind`; the verifier ignores names, it only fills SNI.
pub(crate) fn server_name() -> ServerName<'static> {
    ServerName::try_from("skeind").expect("a fixed valid DNS name")
}

/// The ring provider, named explicitly so no process default is needed.
pub(crate) fn ring_provider() -> Arc<CryptoProvider> {
    #[expect(
        deprecated,
        reason = "rustls 0.23.48 deprecates the ring provider (no post-quantum key exchange); Skein keeps ring, aws-lc-rs needs a C toolchain (#881)"
    )]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(provider)
}

pub(crate) fn pinned(pin: KeyPin) -> Result<PinnedTls, rustls::Error> {
    pinned_with(&ring_provider(), pin)
}

/// [`pinned`] with the provider named, so a test can make the setup fail.
pub(crate) fn pinned_with(
    provider: &Arc<CryptoProvider>,
    pin: KeyPin,
) -> Result<PinnedTls, rustls::Error> {
    let mismatch = Arc::new(AtomicBool::new(false));
    let verifier = PinnedKeyVerifier {
        pin,
        algorithms: provider.signature_verification_algorithms,
        mismatch: Arc::clone(&mismatch),
    };
    let mut config = ClientConfig::builder_with_provider(Arc::clone(provider))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(PinnedTls {
        connector: TlsConnector::from(Arc::new(config)),
        mismatch,
    })
}

struct PinnedKeyVerifier {
    pin: KeyPin,
    algorithms: WebPkiSupportedAlgorithms,
    mismatch: Arc<AtomicBool>,
}

impl fmt::Debug for PinnedKeyVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PinnedKeyVerifier")
    }
}

/// SHA-256 of the end-entity certificate's DER `SubjectPublicKeyInfo`.
fn spki_hash(end_entity: &CertificateDer<'_>) -> Result<[u8; HASH_LEN], rustls::Error> {
    let cert = EndEntityCert::try_from(end_entity)
        .map_err(|_| rustls::Error::General("server certificate cannot be parsed".into()))?;
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        cert.subject_public_key_info().as_ref(),
    );
    let mut out = [0u8; HASH_LEN];
    out.copy_from_slice(digest.as_ref());
    Ok(out)
}

impl ServerCertVerifier for PinnedKeyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if spki_hash(end_entity)? == self.pin.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            self.mismatch.store(true, Ordering::SeqCst);
            Err(rustls::Error::General(
                "server key is not the pinned key".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
pub(crate) mod tests;
