//! TLS client configuration shared by the gateway and the node simulator: TLS 1.3 only, server certificate
//! verified against the site CA (WM-SEC-04). Crypto provider: aws-lc-rs, which prefers the hybrid post-quantum key
//! exchange X25519MLKEM768 and falls back to X25519 when the broker doesn't offer it.

use std::path::Path;
use std::sync::Arc;

use rustls::ClientConfig;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject;

/// Builds a TLS 1.3-only client configuration that trusts only the CA in `ca_pem`.
///
/// # Errors
///
/// A message when the file can't be read, holds no certificate, or the configuration can't be built.
pub fn client_config(ca_pem: &Path) -> Result<Arc<ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    let certs = CertificateDer::pem_file_iter(ca_pem).map_err(|e| format!("{}: {e}", ca_pem.display()))?;
    for cert in certs {
        roots
            .add(cert.map_err(|e| format!("{}: {e}", ca_pem.display()))?)
            .map_err(|e| format!("{}: {e}", ca_pem.display()))?;
    }
    if roots.is_empty() {
        return Err(format!("{}: no certificate found", ca_pem.display()));
    }
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}
