//! What calls out over HTTP(S), and whom it takes a server's certificate from (decision 2001): Mozilla's authorities, and
//! where those refuse it, the ones an operator named in a PEM file, as `SSL_CERT_FILE` names one.
//!
//! The second try is made while the client connects. `ureq` finishes the TLS handshake there, so a refused certificate is
//! known before anything of a call is sent, and no call can arrive twice by it.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ureq::config::{Config, ConfigBuilder};
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig};
use ureq::typestate::AgentScope;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::time::{Duration, Instant};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, Transport};

/// Whose word a client takes for a server's certificate. A clone shares what was read from the file.
#[derive(Debug, Clone, Default)]
pub struct Trust {
    named: Option<Arc<Named>>,
}

impl Trust {
    /// Mozilla's authorities, and where they refuse a certificate, the ones in the PEM file `roots`.
    pub fn new(roots: Option<PathBuf>) -> Self {
        Self::telling(roots, || {})
    }

    /// The same, calling `told` the first time a certificate is taken by the authorities in `roots`: once for all the
    /// clients made of this and of its clones.
    pub fn telling(roots: Option<PathBuf>, told: impl Fn() + Send + Sync + 'static) -> Self {
        let named =
            |file| Named { file, read: Mutex::default(), told: Box::new(told), said: AtomicBool::new(false) };
        Self { named: roots.map(named).map(Arc::new) }
    }

    /// A client with the settings `configure` gives it. It keeps no connection for its next call unless they say so: the
    /// other side may close a kept one just as a call is written on it. Whom it trusts is not theirs to say: a
    /// `tls_config` among them is not kept.
    pub fn agent(
        &self,
        configure: impl FnOnce(ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope>,
    ) -> ureq::Agent {
        let config = configure(Config::builder().max_idle_connections(0)).tls_config(TlsConfig::default());
        let connector = Connecting { mozilla: DefaultConnector::new(), named: self.named.clone() };
        ureq::Agent::with_parts(config.build(), connector, DefaultResolver::default())
    }
}

/// The authorities an operator named.
struct Named {
    file: PathBuf,
    /// What trusts them alone, once a certificate needed them.
    read: Mutex<Option<Arc<ByThem>>>,
    told: Box<dyn Fn() + Send + Sync>,
    said: AtomicBool,
}

impl fmt::Debug for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Named").field("file", &self.file).finish_non_exhaustive()
    }
}

/// A connector keeps the authorities it was first used with, so each reading of the file has its own.
struct ByThem {
    tls: TlsConfig,
    connector: DefaultConnector,
}

impl Named {
    fn by_them(&self) -> Result<Arc<ByThem>, RootsError> {
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(by_them) = &*read {
            return Ok(Arc::clone(by_them));
        }
        let by_them = ByThem { tls: trusts_only(&self.file)?, connector: DefaultConnector::new() };
        Ok(Arc::clone(read.insert(Arc::new(by_them))))
    }

    /// Has the next call read the file anew, unless another did since `refused` was read.
    fn forget(&self, refused: &Arc<ByThem>) {
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        if read.as_ref().is_some_and(|by_them| Arc::ptr_eq(by_them, refused)) {
            *read = None;
        }
    }

    /// Connects by the named authorities, where Mozilla's refused the certificate with `mozilla`.
    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        mozilla: &ureq::Error,
    ) -> Result<Option<Box<dyn Transport>>, ureq::Error> {
        let by_them = self.by_them().map_err(|why| other(format!("{} ({why})", reason(mozilla))))?;
        let config = trusting(&by_them.tls, details.config);
        let connected = by_them.connector.connect(&once_more(details, &config)?, None);
        match &connected {
            Err(by_it) if not_trusted(by_it) => {
                self.forget(&by_them);
                let (file, first, then) = (self.file.display(), reason(mozilla), reason(by_it));
                return Err(other(format!("{first} (SSL_CERT_FILE names {file}, and by it: {then})")));
            }
            Ok(_) if !self.said.swap(true, Ordering::Relaxed) => (self.told)(),
            _ => {}
        }
        connected
    }
}

/// Connects by Mozilla's authorities, and where they refuse the certificate, by the named ones.
#[derive(Debug)]
struct Connecting {
    mozilla: DefaultConnector,
    named: Option<Arc<Named>>,
}

impl Connector for Connecting {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let connected = self.mozilla.connect(details, chained);
        match (&connected, &self.named) {
            (Err(error), Some(named)) if not_trusted(error) => named.connect(details, error),
            _ => connected,
        }
    }
}

/// `config` trusting `tls` in place of what it trusts: every setting that connecting reads, since `ureq` makes no
/// builder of a `Config` (and a request, or the way to a proxy, may have one of its own).
fn trusting(tls: &TlsConfig, config: &Config) -> Config {
    Config::builder()
        .tls_config(tls.clone())
        .proxy(config.proxy().cloned())
        .ip_family(config.ip_family())
        .no_delay(config.no_delay())
        .user_agent(config.user_agent().clone())
        .input_buffer_size(config.input_buffer_size())
        .output_buffer_size(config.output_buffer_size())
        .build()
}

/// `details` for a second try with `config`, in the time the first one left.
fn once_more<'a>(
    details: &ConnectionDetails<'a>,
    config: &'a Config,
) -> Result<ConnectionDetails<'a>, ureq::Error> {
    let now = (details.current_time)();
    let mut timeout = details.timeout;
    if let (Duration::Exact(limit), Instant::Exact(began), Instant::Exact(at)) =
        (timeout.after, details.now, now)
    {
        let left = limit.saturating_sub(at.saturating_duration_since(began));
        if left.is_zero() {
            return Err(ureq::Error::Timeout(timeout.reason));
        }
        timeout.after = Duration::Exact(left);
    }
    // The way to a proxy is the client's own connector again, which would keep `config`'s authorities as Mozilla's: it
    // is trusted as in the first try.
    let (run, tls) = (Arc::clone(&details.run_connector), details.config.tls_config().clone());
    let request_level = details.request_level;
    let to_proxy = move |proxy: &ConnectionDetails<'_>| {
        let config = trusting(&tls, proxy.config);
        run(&ConnectionDetails { config: &config, request_level, ..again(proxy) })
    };
    Ok(ConnectionDetails {
        config,
        // The connector is this file's alone: it may keep what it makes of `config`'s authorities.
        request_level: false,
        now,
        timeout,
        run_connector: Arc::new(to_proxy),
        ..again(details)
    })
}

/// The same `details`, which `ureq` makes no clone of.
fn again<'a>(details: &ConnectionDetails<'a>) -> ConnectionDetails<'a> {
    ConnectionDetails {
        uri: details.uri,
        addrs: details.addrs.clone(),
        config: details.config,
        request_level: details.request_level,
        resolver: details.resolver,
        now: details.now,
        timeout: details.timeout,
        current_time: Arc::clone(&details.current_time),
        run_connector: Arc::clone(&details.run_connector),
        register_shutdown: Arc::clone(&details.register_shutdown),
    }
}

/// Whether the server's certificate was refused, and so nothing sent to it.
fn not_trusted(error: &ureq::Error) -> bool {
    let ureq::Error::Io(error) = error else { return false };
    let tls = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>());
    matches!(tls, Some(rustls::Error::InvalidCertificate(_)))
}

/// Why a certificate was refused, without the kind of error `ureq` puts before it.
fn reason(error: &ureq::Error) -> String {
    let error = error.to_string();
    error.strip_prefix("io: ").unwrap_or(&error).to_owned()
}

fn other(why: String) -> ureq::Error {
    ureq::Error::Io(std::io::Error::other(why))
}

/// Why no authority was read from a PEM file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("could not read the root certificates in {}: {why}", file.display())]
pub struct RootsError {
    pub file: PathBuf,
    pub why: String,
}

/// Trusts the root certificates in the PEM file `roots`, as `SSL_CERT_FILE` names one, and no others.
pub fn trusts_only(roots: &Path) -> Result<TlsConfig, RootsError> {
    Ok(TlsConfig::builder().root_certs(RootCerts::Specific(Arc::new(certificates(roots)?))).build())
}

fn certificates(path: &Path) -> Result<Vec<Certificate<'static>>, RootsError> {
    let refused = |why: String| RootsError { file: path.to_owned(), why };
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
#[path = "lib_tests.rs"]
mod tests;
