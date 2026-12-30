//! Whom the control plane takes its vendors' certificates from (decision 2228): Mozilla's authorities, and where those
//! refuse one, the ones its operator named in `SSL_CERT_FILE`. It makes one [`Trust`] as it starts, for every vendor's
//! client to be made with.

use std::path::{Path, PathBuf};

use weft_reach::Trust;

/// The file `SSL_CERT_FILE` names, read through `get`; none when it is unset or empty.
pub fn named(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    get("SSL_CERT_FILE").filter(|file| !file.is_empty()).map(PathBuf::from)
}

/// The control plane's one `Trust`, going by `file` too, which warns the first time a call to a vendor needed it.
pub fn of(file: Option<&Path>) -> Trust {
    let Some(file) = file.map(Path::to_owned) else { return Trust::default() };
    let shown = file.display().to_string();
    Trust::telling(Some(file), move || {
        tracing::warn!(
            file = %shown,
            "calls to vendors go by the authority that SSL_CERT_FILE names, as Mozilla's refuse a vendor's certificate: \
             whoever holds that authority can read these calls and change their answers, who GitHub says is signing in \
             among them"
        );
    })
}

/// What the operator is told of `file` as the control plane starts.
pub fn said(file: &Path) -> String {
    format!(
        "SSL_CERT_FILE names {}: calls to GitHub go by it where Mozilla's authorities refuse a certificate, and so do \
         those to a DNS provider, teams' cloud accounts, Stripe, Vercel, Web Risk and PostHog; webhooks, uptime checks \
         and custom domains' certificates are checked against that file alone, so it must hold the public authorities \
         too",
        file.display()
    )
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
