//! The rustls server configuration of the network listener (#978).

use std::io;
use std::sync::Arc;

use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};

use crate::tls_identity::TlsIdentity;

/// The ring provider, named explicitly so no process default is needed
/// (the same reasoning as `crate::tls::install_rustls_provider`, #881).
pub(super) fn ring_provider() -> Arc<CryptoProvider> {
    #[expect(
        deprecated,
        reason = "rustls 0.23.48 deprecates the ring provider (no post-quantum key exchange); Skein keeps ring, aws-lc-rs needs a C toolchain (#881)"
    )]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(provider)
}

/// A `ServerConfig` serving `identity`'s certificate: the ring provider named
/// explicitly (so no process default is needed), TLS 1.3 and 1.2, no client
/// certificates, ALPN `http/1.1` only.
///
/// # Errors
/// The identity's PEM does not parse, or the key does not fit the certificate.
pub fn server_config(identity: &TlsIdentity) -> io::Result<Arc<ServerConfig>> {
    let bad = |what: &str, e: rustls_pki_types::pem::Error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("tls identity {what}: {e}"),
        )
    };
    let certs = CertificateDer::pem_slice_iter(identity.cert_pem().as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| bad("certificate", e))?;
    let key = PrivateKeyDer::from_pem_slice(identity.secret_private_key_pem().as_bytes())
        .map_err(|e| bad("key", e))?;
    let mut config = ServerConfig::builder_with_provider(ring_provider())
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}
