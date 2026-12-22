//! Certificates kept on disk for the next start (`<data>/certs/<host>.json`).

use std::path::Path;
use std::sync::Arc;

use rustls::crypto::ring::sign::any_supported_type;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use weft_domain::Timestamp;
use weft_domain::certificate_orders::retry_after;
use weft_ports::IssuedCertificate;

/// A certificate as kept on disk.
#[derive(Serialize, Deserialize)]
struct Kept {
    chain_pem: String,
    key_pem: String,
    not_after: u64,
}

/// A certificate this router serves.
pub(crate) struct Loaded {
    pub(crate) key: Arc<CertifiedKey>,
    pub(crate) not_after: Timestamp,
    /// For one served from memory alone, what is still to be written.
    pub(crate) unkept: Option<Unkept>,
}

/// A certificate that is not on disk: why, and when writing it is tried again.
#[derive(Clone)]
pub(crate) struct Unkept {
    bytes: Vec<u8>,
    tries: u32,
    pub(crate) why: String,
    pub(crate) again: Timestamp,
}

impl Loaded {
    /// The certificate kept at `path`; `None` where that is not one Weft can serve.
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let kept: Kept = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let key = certified(&kept.chain_pem, &kept.key_pem).ok()?;
        Some(Self { key, not_after: Timestamp::from_millis(kept.not_after), unkept: None })
    }

    /// `issued` as it is served, and what of it is to be written for the next start; or why it cannot be served.
    pub(crate) fn of(issued: &IssuedCertificate) -> Result<(Self, Unkept), String> {
        let key = certified(&issued.chain_pem, &issued.key_pem)?;
        let kept = Kept {
            chain_pem: issued.chain_pem.clone(),
            key_pem: issued.key_pem.clone(),
            not_after: issued.not_after.as_millis(),
        };
        let bytes = serde_json::to_vec(&kept).map_err(|e| e.to_string())?;
        let to_keep = Unkept { bytes, tries: 0, why: String::new(), again: Timestamp::from_millis(0) };
        Ok((Self { key, not_after: issued.not_after, unkept: None }, to_keep))
    }
}

impl Unkept {
    /// Writes the certificate for `host` under `dir`: `None` once it is kept, or what is to be tried again, later each
    /// time.
    pub(crate) fn write(self, dir: &Path, host: &str, now: Timestamp) -> Option<Self> {
        let why = write_private(&dir.join(file_for(host)), &self.bytes).err()?;
        let tries = self.tries.saturating_add(1);
        Some(Self { tries, why, again: now.plus(retry_after(tries)), ..self })
    }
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
fn certified(chain_pem: &str, key_pem: &str) -> Result<Arc<CertifiedKey>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("the certificate is not PEM: {e}"))?;
    let key =
        PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|e| format!("the key is not PEM: {e}"))?;
    let key = any_supported_type(&key).map_err(|e| format!("the key cannot sign: {e}"))?;
    Ok(Arc::new(CertifiedKey::new(chain, key)))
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
