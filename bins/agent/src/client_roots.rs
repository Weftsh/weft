//! Whom the agent takes its control plane's certificate from (decision 2001): Mozilla's authorities, and where those
//! refuse it, the ones the server's operator named in `SSL_CERT_FILE`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ureq::tls::TlsConfig;

use super::Client;
use super::again::Answer;
use crate::release_check::not_trusted;

/// What every call to the control plane is sent through.
#[derive(Clone)]
pub(super) struct Reach {
    limit: Duration,
    mozilla: ureq::Agent,
    /// The PEM file that `SSL_CERT_FILE` names.
    roots: Option<PathBuf>,
    /// What trusts the authorities in `roots` alone, once a certificate needed them.
    named: Arc<Mutex<Option<ureq::Agent>>>,
}

impl Client {
    /// Has every call take a certificate from the authorities in `roots` too, where Mozilla's refuse it.
    pub(crate) fn trusts_too(&mut self, roots: Option<PathBuf>) {
        self.reach.roots = roots;
    }
}

impl Reach {
    /// Trusts Mozilla's authorities, and gives a call up after `limit`.
    pub(super) fn new(limit: Duration) -> Self {
        let mozilla = agent(limit, TlsConfig::default());
        Self { limit, mozilla, roots: None, named: Arc::default() }
    }

    /// Sends with `send`, and once more by the named authorities where Mozilla's refused the certificate. Nothing of the
    /// call was sent then: a certificate is judged before the first byte of a request.
    pub(super) fn call(&self, send: impl Fn(&ureq::Agent) -> Answer) -> Answer {
        let answer = send(&self.mozilla);
        let (Err(error), Some(roots)) = (&answer, &self.roots) else { return answer };
        if !not_trusted(error) {
            return answer;
        }
        let named = self.named(roots).map_err(|why| refused(error, &why))?;
        let answer = send(&named);
        match &answer {
            Err(error) if not_trusted(error) => {
                // Read anew at the next call: the operator may have put another authority there since.
                *self.named.lock().unwrap_or_else(PoisonError::into_inner) = None;
                Err(refused(error, &format!("SSL_CERT_FILE names {}", roots.display())))
            }
            _ => answer,
        }
    }

    fn named(&self, roots: &Path) -> Result<ureq::Agent, String> {
        let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(agent) = &*named {
            return Ok(agent.clone());
        }
        let tls = weft_adapter_toolchains::trusts_only(roots).map_err(|e| e.to_string())?;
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

/// `error`, a refused certificate, with what the operator can look at.
fn refused(error: &ureq::Error, why: &str) -> ureq::Error {
    let error = error.to_string();
    let error = error.strip_prefix("io: ").unwrap_or(&error);
    ureq::Error::Io(std::io::Error::other(format!("{error} ({why})")))
}

#[cfg(test)]
#[path = "client_roots_tests.rs"]
mod tests;
