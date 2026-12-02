//! HTTPS for the hosts this server answers (decision 0018). Certificates are issued on the server: the
//! router answers the authority's HTTP-01 challenges on port 80 and keeps each certificate in
//! `<data>/certs/<host>.json` (readable by the router alone), loaded at start and picked per connection by
//! the name the browser asks for (SNI). It asks for a certificate for every host whose build is on this
//! server and that has none, or one with less than 30 days left; a host the authority refuses is tried
//! again an hour later, so a host whose DNS points elsewhere never runs into the authority's limits.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use rustls::crypto::ring::sign::any_supported_type;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use weft_domain::Timestamp;
use weft_ports::{CertError, CertificateAuthority, Http01, IssuedCertificate};

/// Renew this long before a certificate runs out.
const RENEW_BEFORE: Duration = Duration::from_secs(30 * 24 * 3600);
/// After a refusal, wait this long before asking for that host again.
const RETRY_AFTER: Duration = Duration::from_secs(3600);

/// The authority as the router holds it: whichever adapter it was given, behind one object-safe trait.
pub trait IssueFrom: Send + Sync {
    fn issue<'a>(
        &'a self,
        host: &'a str,
        http01: &'a dyn Http01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>>;
}

impl<T: CertificateAuthority> IssueFrom for T {
    fn issue<'a>(
        &'a self,
        host: &'a str,
        http01: &'a dyn Http01,
    ) -> Pin<Box<dyn Future<Output = Result<IssuedCertificate, CertError>> + Send + 'a>> {
        Box::pin(CertificateAuthority::issue(self, host, http01))
    }
}

/// A certificate as kept on disk.
#[derive(Serialize, Deserialize)]
struct Kept {
    chain_pem: String,
    key_pem: String,
    not_after: u64,
}

struct Loaded {
    key: Arc<CertifiedKey>,
    not_after: Timestamp,
}

/// The server's certificates, its HTTP-01 answers, and the authority that issues them.
pub struct Certificates {
    dir: PathBuf,
    authority: Box<dyn IssueFrom>,
    loaded: RwLock<HashMap<String, Loaded>>,
    challenges: Mutex<HashMap<String, String>>,
    /// Hosts the authority refused, and when to ask again.
    refused: Mutex<HashMap<String, Timestamp>>,
}

impl std::fmt::Debug for Certificates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Certificates").field("dir", &self.dir).finish_non_exhaustive()
    }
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

/// Whether a public authority could ever issue for `host`: names reserved for tests and local networks,
/// and addresses, cannot have one.
pub(crate) fn public(host: &str) -> bool {
    const RESERVED: [&str; 6] = [".localhost", ".local", ".internal", ".invalid", ".test", ".example"];
    host.contains('.')
        && !RESERVED.iter().any(|suffix| host.ends_with(suffix))
        && host.parse::<std::net::IpAddr>().is_err()
        && !host.chars().all(|c| c.is_ascii_digit() || c == '.')
}

impl Certificates {
    /// The certificates kept in `dir`, issued from now on by `authority`.
    pub fn load(dir: impl Into<PathBuf>, authority: impl CertificateAuthority + 'static) -> Self {
        let dir = dir.into();
        let mut loaded = HashMap::new();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(host) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else { continue };
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let kept =
                std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
            match kept.map(|kept| (certified(&kept.chain_pem, &kept.key_pem), kept.not_after)) {
                Some((Ok(key), not_after)) => {
                    loaded.insert(host, Loaded { key, not_after: Timestamp::from_millis(not_after) });
                }
                _ => eprintln!(
                    "{} is not a certificate Weft can serve; it will be issued again",
                    path.display()
                ),
            }
        }
        Self {
            dir,
            authority: Box::new(authority),
            loaded: RwLock::new(loaded),
            challenges: Mutex::default(),
            refused: Mutex::default(),
        }
    }

    /// Whether `host` has a certificate to serve.
    pub fn has(&self, host: &str) -> bool {
        self.loaded.read().unwrap_or_else(PoisonError::into_inner).contains_key(host)
    }

    /// Whether `host` should be issued a certificate now.
    fn wants(&self, host: &str, now: Timestamp) -> bool {
        let refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner).get(host).copied();
        if refused.is_some_and(|until| now < until) || !public(host) {
            return false;
        }
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        loaded.get(host).is_none_or(|cert| cert.not_after < now.plus(RENEW_BEFORE))
    }

    /// Issues what `hosts` lack, one at a time. Returns what went wrong, for the log.
    pub async fn issue_for(&self, hosts: &[String], now: Timestamp) -> Vec<String> {
        let mut problems = Vec::new();
        for host in hosts.iter().filter(|host| self.wants(host, now)) {
            match self.authority.issue(host, self).await {
                Ok(issued) => {
                    if let Err(reason) = self.keep(host, &issued) {
                        problems.push(format!("{host}: {reason}"));
                    }
                }
                Err(error) => {
                    self.refused
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(host.clone(), now.plus(RETRY_AFTER));
                    problems.push(format!("{host}: {error}; trying again in an hour"));
                }
            }
        }
        problems
    }

    /// Serves `issued` for `host` from now on, and keeps it for the next start.
    fn keep(&self, host: &str, issued: &IssuedCertificate) -> Result<(), String> {
        let key = certified(&issued.chain_pem, &issued.key_pem)?;
        let kept = Kept {
            chain_pem: issued.chain_pem.clone(),
            key_pem: issued.key_pem.clone(),
            not_after: issued.not_after.as_millis(),
        };
        write_private(
            &self.dir.join(format!("{host}.json")),
            &serde_json::to_vec(&kept).map_err(|e| e.to_string())?,
        )?;
        let loaded = Loaded { key, not_after: issued.not_after };
        self.loaded.write().unwrap_or_else(PoisonError::into_inner).insert(host.to_owned(), loaded);
        Ok(())
    }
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

impl Http01 for Certificates {
    fn put(&self, token: &str, key_authorization: &str) {
        let mut challenges = self.challenges.lock().unwrap_or_else(PoisonError::into_inner);
        challenges.insert(token.to_owned(), key_authorization.to_owned());
    }

    fn remove(&self, token: &str) {
        self.challenges.lock().unwrap_or_else(PoisonError::into_inner).remove(token);
    }

    fn answer(&self, token: &str) -> Option<String> {
        self.challenges.lock().unwrap_or_else(PoisonError::into_inner).get(token).cloned()
    }
}

impl ResolvesServerCert for Certificates {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let host = hello.server_name()?.to_ascii_lowercase();
        self.loaded
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&host)
            .map(|cert| Arc::clone(&cert.key))
    }
}
