//! Whom the agent takes its control plane's certificate from (decision 2001): Mozilla's authorities, and where those
//! refuse it, the ones the server's operator named in `SSL_CERT_FILE`.

use std::path::PathBuf;
use std::time::Duration;

use weft_reach::Trust;

use super::Client;

impl Client {
    /// Has every call take a certificate from the authorities in `roots` too, where Mozilla's refuse it, and those to the
    /// team's bucket as well.
    pub(crate) fn trusts_too(&mut self, roots: Option<PathBuf>) {
        self.bucket_trust = crate::shelf::trust(roots.clone());
        self.http = calling(&trust(roots));
    }

    /// Whom calls to the team's bucket take its certificate from.
    pub(crate) fn bucket_trust(&self) -> &Trust {
        &self.bucket_trust
    }
}

/// What every call to the control plane is sent through, by `trust`. A call that outlasts the longest hold by 30 seconds
/// is given up on, so a control plane that stopped answering mid-call cannot stall the agent (decision 0043). It keeps
/// its connections for the next calls, for far less than the 150 seconds after which the control plane closes one.
pub(super) fn calling(trust: &Trust) -> ureq::Agent {
    let limit = Duration::from_secs(weft_contracts::MAX_HOLD_SECONDS + 30);
    trust.agent(|config| {
        config
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            .max_idle_connections(10)
            .max_idle_age(Duration::from_secs(15))
    })
}

/// Goes by the authorities in `roots` too, and warns the first time they are what let a call through.
fn trust(roots: Option<PathBuf>) -> Trust {
    let Some(roots) = roots else { return Trust::default() };
    let file = roots.display().to_string();
    Trust::telling(Some(roots), move || {
        tracing::warn!(
            %file,
            "calls to the control plane go by the authority that SSL_CERT_FILE names, as Mozilla's refuse its \
             certificate: whoever holds that authority can read these calls and change their answers"
        );
    })
}

#[cfg(test)]
#[path = "client_trust_tests.rs"]
mod tests;
