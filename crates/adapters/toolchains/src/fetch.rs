//! Fetching what nodejs.org and the npm registry publish: over HTTPS (or HTTP), or from a folder for a `file://`
//! address (a mirror, or a stand-in in tests).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig};
use weft_ports::{ToolchainError, read_at_most};

/// The most one download may be: Bun's archive, the largest, is about 40 MB.
const MOST: u64 = 512 * 1024 * 1024;
/// How long one download may take.
const LIMIT: Duration = Duration::from_secs(600);

/// What an address answered.
pub(crate) enum Got {
    Found(Vec<u8>),
    /// Nothing is there (404, or no such file).
    Missing,
}

pub(crate) struct Fetcher {
    http: ureq::Agent,
}

impl Fetcher {
    /// Trusting the root certificates in `roots` (a PEM bundle, as `SSL_CERT_FILE` names) in place of Mozilla's.
    pub(crate) fn new(roots: Option<&Path>) -> Result<Self, ToolchainError> {
        let mut config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(LIMIT))
            .user_agent("weft-agent");
        if let Some(roots) = roots {
            config = config.tls_config(trusts_only(roots)?);
        }
        Ok(Self { http: config.build().into() })
    }

    /// The bytes at `url`; `what` names it in an error.
    pub(crate) fn get(&self, url: &str, what: &str) -> Result<Got, ToolchainError> {
        let failed = |why: String| ToolchainError::Fetch { what: what.to_owned(), why };
        if let Some(path) = url.strip_prefix("file://") {
            return match std::fs::read(path) {
                Ok(bytes) => Ok(Got::Found(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Got::Missing),
                Err(e) => Err(failed(e.to_string())),
            };
        }
        let mut answer = self.http.get(url).call().map_err(|e| failed(e.to_string()))?;
        match answer.status().as_u16() {
            200 => read_at_most(answer.body_mut().as_reader(), MOST)
                .map(Got::Found)
                .map_err(|e| failed(e.to_string())),
            404 => Ok(Got::Missing),
            status => Err(failed(format!("{} answered {status}", host(url)))),
        }
    }

    /// The bytes at `url`, which must be there.
    pub(crate) fn must(&self, url: &str, what: &str) -> Result<Vec<u8>, ToolchainError> {
        match self.get(url, what)? {
            Got::Found(bytes) => Ok(bytes),
            Got::Missing => {
                Err(ToolchainError::Fetch { what: what.to_owned(), why: format!("{url} has nothing") })
            }
        }
    }
}

/// Where `url` is, as the build's log says it: its host, or for a `file://` address its folder.
pub(crate) fn host(url: &str) -> String {
    if let Some(path) = url.strip_prefix("file://") {
        return path.to_owned();
    }
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit_once('@').map_or(host, |(_, host)| host).to_owned()
}

/// Trusts the root certificates in the PEM file `roots`, as `SSL_CERT_FILE` names one, and no others.
pub fn trusts_only(roots: &Path) -> Result<TlsConfig, ToolchainError> {
    Ok(TlsConfig::builder().root_certs(RootCerts::Specific(Arc::new(certificates(roots)?))).build())
}

fn certificates(path: &Path) -> Result<Vec<Certificate<'static>>, ToolchainError> {
    let refused = |why: String| {
        ToolchainError::Io(format!("could not read the root certificates in {}: {why}", path.display()))
    };
    let pem = std::fs::read(path).map_err(|e| refused(e.to_string()))?;
    let mut found = Vec::new();
    for item in ureq::tls::parse_pem(&pem) {
        if let PemItem::Certificate(certificate) = item.map_err(|e| refused(e.to_string()))? {
            found.push(certificate);
        }
    }
    if found.is_empty() {
        return Err(refused("it holds no certificate".to_owned()));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_where_an_address_is_by_its_host() {
        assert_eq!(host("https://nodejs.org/dist/v22.11.0/x.tar.gz"), "nodejs.org");
        assert_eq!(host("https://user@registry.npmjs.org:443/pnpm"), "registry.npmjs.org:443");
        assert_eq!(host("file:///srv/mirror/dist"), "/srv/mirror/dist");
    }

    #[test]
    fn reads_a_file_address_and_says_when_nothing_is_there() {
        let dir = weft_testkit::TempDir::new("fetch-file");
        std::fs::write(dir.path().join("index.json"), "[]").unwrap();
        let fetcher = Fetcher::new(None).unwrap();
        let base = format!("file://{}", dir.path().display());
        assert!(
            matches!(fetcher.get(&format!("{base}/index.json"), "the index").unwrap(), Got::Found(b) if b == b"[]")
        );
        assert!(matches!(fetcher.get(&format!("{base}/nothing"), "nothing").unwrap(), Got::Missing));
        let missing = fetcher.must(&format!("{base}/nothing"), "Node's index").unwrap_err();
        assert!(missing.to_string().starts_with("could not fetch Node's index: "), "{missing}");
    }

    #[test]
    fn refuses_a_root_certificate_file_with_no_certificate_in_it() {
        let dir = weft_testkit::TempDir::new("fetch-roots");
        let path = dir.path().join("roots.pem");
        std::fs::write(&path, "nothing here").unwrap();
        let refused = Fetcher::new(Some(&path)).err().unwrap();
        assert!(refused.to_string().contains("holds no certificate"), "{refused}");
    }
}
