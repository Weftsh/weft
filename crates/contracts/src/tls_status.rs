//! Per-host TLS/ACME standing on the wire (decision 0210): the router's word in its load report, the agent's to
//! the control plane, and what diagnose and domain status show.

use serde::{Deserialize, Serialize};
use weft_domain::kept;

/// One host's TLS/ACME standing, as the router last said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TlsHostStatus {
    pub host: String,
    /// `active`, `waiting_dns`, or `refused`.
    pub state: String,
    /// Why it waits or was refused: observed vs expected addresses, or the ACME error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// When an active certificate ends, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_after: Option<u64>,
    /// How many ACME refusals in a row, for `refused`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<u32>,
    /// When the router will try again, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<u64>,
    /// Addresses DNS currently resolves the host to, while `waiting_dns`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed: Vec<String>,
    /// Addresses this router answers at, while `waiting_dns`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expected: Vec<String>,
}

impl TlsHostStatus {
    /// Held to what is kept of a server's word: a host as long as DNS allows, a few lines of why, and the addresses a
    /// name has.
    #[must_use]
    pub fn bounded(self) -> Self {
        let addresses = |all: Vec<String>| all.iter().take(32).map(|address| kept(address, 64)).collect();
        Self {
            host: kept(&self.host, 300),
            state: kept(&self.state, 64),
            detail: self.detail.map(|why| kept(&why, 2_000)),
            observed: addresses(self.observed),
            expected: addresses(self.expected),
            ..self
        }
    }
}

impl From<TlsHostStatus> for weft_domain::HostTls {
    fn from(status: TlsHostStatus) -> Self {
        Self {
            host: status.host,
            state: status.state,
            detail: status.detail,
            not_after: status.not_after,
            failures: status.failures,
            retry_at: status.retry_at,
            observed: status.observed,
            expected: status.expected,
        }
    }
}

impl From<weft_domain::HostTls> for TlsHostStatus {
    fn from(status: weft_domain::HostTls) -> Self {
        Self {
            host: status.host,
            state: status.state,
            detail: status.detail,
            not_after: status.not_after,
            failures: status.failures,
            retry_at: status.retry_at,
            observed: status.observed,
            expected: status.expected,
        }
    }
}
