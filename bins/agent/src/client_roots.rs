//! Whom the agent takes its control plane's certificate from (decision 2001): Mozilla's authorities, and where those
//! refuse it, the ones the server's operator named in `SSL_CERT_FILE`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ureq::tls::TlsConfig;

use super::Client;
use super::again::Answer;
use crate::release_check::{not_trusted, reason, refused_by_both};

/// What every call to the control plane is sent through.
#[derive(Clone)]
pub(super) struct Reach {
    limit: Duration,
    mozilla: ureq::Agent,
    /// The PEM file that `SSL_CERT_FILE` names.
    roots: Option<PathBuf>,
    /// What trusts the authorities in `roots` alone, once a certificate needed them.
    named: Arc<Mutex<Option<ureq::Agent>>>,
    /// Whether the log says that a call went by them.
    said: Arc<AtomicBool>,
}

impl Client {
    /// Has every call take a certificate from the authorities in `roots` too, where Mozilla's refuse it, and those to the
    /// team's bucket as well.
    pub(crate) fn trusts_too(&mut self, roots: Option<PathBuf>) {
        self.bucket_trust = crate::shelf::trust(roots.clone());
        self.reach.roots = roots;
    }

    /// Whom calls to the team's bucket take its certificate from.
    pub(crate) fn bucket_trust(&self) -> &weft_reach::Trust {
        &self.bucket_trust
    }
}

impl Reach {
    /// Trusts Mozilla's authorities, and gives a call up after `limit`.
    pub(super) fn new(limit: Duration) -> Self {
        let mozilla = agent(limit, TlsConfig::default());
        Self { limit, mozilla, roots: None, named: Arc::default(), said: Arc::default() }
    }

    /// Sends with `send`, and once more by the named authorities where Mozilla's refused the certificate. Nothing of the
    /// call was sent then: a certificate is judged before the first byte of a request.
    pub(super) fn call(&self, send: impl Fn(&ureq::Agent) -> Answer) -> Answer {
        let answer = send(&self.mozilla);
        let (Err(error), Some(roots)) = (&answer, &self.roots) else { return answer };
        if !not_trusted(error) {
            return answer;
        }
        let named = self.named(roots).map_err(|why| other(format!("{} ({why})", reason(error))))?;
        let answer = send(&named);
        match &answer {
            Err(by_it) if not_trusted(by_it) => {
                // Read anew at the next call: the operator may have put another authority there since.
                *self.named.lock().unwrap_or_else(PoisonError::into_inner) = None;
                return Err(other(refused_by_both(error, roots, by_it)));
            }
            Ok(_) if !self.said.swap(true, Ordering::Relaxed) => tracing::warn!(
                file = %roots.display(),
                "calls to the control plane go by the authority that SSL_CERT_FILE names, as Mozilla's refuse its \
                 certificate: whoever holds that authority can read these calls and change their answers"
            ),
            _ => {}
        }
        answer
    }

    fn named(&self, roots: &Path) -> Result<ureq::Agent, String> {
        let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(agent) = &*named {
            return Ok(agent.clone());
        }
        let tls = weft_reach::trusts_only(roots).map_err(|e| e.to_string())?;
        Ok(named.insert(agent(self.limit, tls)).clone())
    }
}

fn agent(limit: Duration, tls: TlsConfig) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(limit))
        .tls_config(tls)
        .build()
        .into()
}

fn other(why: String) -> ureq::Error {
    ureq::Error::Io(std::io::Error::other(why))
}

#[cfg(test)]
#[path = "client_roots_tests.rs"]
mod tests;
