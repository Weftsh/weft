//! Certificates kept on disk for the next start (`<data>/certs/<host>.json`).

use std::path::Path;
use std::sync::Arc;

use rustls::crypto::ring::sign::any_supported_type;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use weft_domain::Timestamp;
use weft_ports::IssuedCertificate;

/// A certificate as kept on disk.
#[derive(Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) chain_pem: String,
    pub(crate) key_pem: String,
    pub(crate) not_after: u64,
}

pub(crate) struct Loaded {
    pub(crate) key: Arc<CertifiedKey>,
    pub(crate) not_after: Timestamp,
}

/// The file a certificate for `host` is kept in: a wildcard's `*` is `_` there.
pub(crate) fn file_for(host: &str) -> String {
    match host.strip_prefix("*.") {
        Some(domain) => format!("_.{domain}.json"),
        None => format!("{host}.json"),
    }
}

/// The wildcard that would cover `host`: `*.` and every label of it but its first.
pub(crate) fn wildcard_over(host: &str) -> Option<String> {
    host.split_once('.').map(|(_, domain)| format!("*.{domain}"))
}

/// The key and chain in `issued`, as rustls serves them.
pub(crate) fn certified(chain_pem: &str, key_pem: &str) -> Result<Arc<CertifiedKey>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("the certificate is not PEM: {e}"))?;
    let key =
        PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|e| format!("the key is not PEM: {e}"))?;
    let key = any_supported_type(&key).map_err(|e| format!("the key cannot sign: {e}"))?;
    Ok(Arc::new(CertifiedKey::new(chain, key)))
}

/// Serves `issued` for `host` from now on under `dir`, returning the loaded key.
pub(crate) fn keep(dir: &Path, host: &str, issued: &IssuedCertificate) -> Result<Loaded, String> {
    let key = certified(&issued.chain_pem, &issued.key_pem)?;
    let kept = Kept {
        chain_pem: issued.chain_pem.clone(),
        key_pem: issued.key_pem.clone(),
        not_after: issued.not_after.as_millis(),
    };
    write_private(&dir.join(file_for(host)), &serde_json::to_vec(&kept).map_err(|e| e.to_string())?)?;
    Ok(Loaded { key, not_after: issued.not_after })
}

/// Writes `bytes` to `path`, readable by this user alone, atomically.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("json.tmp");
    let written = (|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&temp)?, bytes)?;
        std::fs::rename(&temp, path)
    })();
    written.map_err(|e| format!("cannot keep {}: {e}", path.display()))
}
