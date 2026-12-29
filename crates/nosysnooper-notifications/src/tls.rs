//! A self-signed certificate made on first run. Phones pin its SHA-256, which
//! they learn from the pairing QR code, so no certificate authority is needed.

use anyhow::{Context, Result};
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use std::path::Path;
use std::sync::Arc;

pub struct Identity {
    pub server: Arc<rustls::ServerConfig>,
    pub fingerprint: String,
}

// ring is chosen to avoid aws-lc and its C build dependencies.
#[allow(deprecated)]
pub fn load_or_create(dir: &Path) -> Result<Identity> {
    let cert_path = dir.join("tls.cert.pem");
    let key_path = dir.join("tls.key.pem");
    if !cert_path.exists() || !key_path.exists() {
        let ck = rcgen::generate_simple_self_signed(vec!["nosysnooper.local".to_string()])?;
        std::fs::write(&cert_path, ck.cert.pem())?;
        use std::io::Write;
        let _ = std::fs::remove_file(&key_path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&key_path)?
            .write_all(ck.key_pair.serialize_pem().as_bytes())?;
    }
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&cert_path)?.collect::<std::result::Result<_, _>>()?;
    let key = PrivateKeyDer::from_pem_file(&key_path).context("no TLS key")?;
    let fingerprint = nosysnooper_security::sha256_hex(certs.first().context("no TLS certificate")?.as_ref());
    let server = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    Ok(Identity { server: Arc::new(server), fingerprint })
}
