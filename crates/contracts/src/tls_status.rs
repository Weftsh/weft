//! Per-host TLS/ACME standing on the wire (decision 0210): the router's word in its load report, the agent's to
//! the control plane, and what diagnose and domain status show.

use serde::{Deserialize, Serialize};
use weft_domain::{HostTls, SaidTls};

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

impl From<TlsHostStatus> for SaidTls {
    fn from(said: TlsHostStatus) -> Self {
        Self {
            host: said.host,
            state: said.state,
            detail: said.detail,
            not_after: said.not_after,
            failures: said.failures,
            retry_at: said.retry_at,
            observed: said.observed,
            expected: said.expected,
        }
    }
}

impl From<HostTls> for TlsHostStatus {
    fn from(host: HostTls) -> Self {
        let said = SaidTls::from(host);
        Self {
            host: said.host,
            state: said.state,
            detail: said.detail,
            not_after: said.not_after,
            failures: said.failures,
            retry_at: said.retry_at,
            observed: said.observed,
            expected: said.expected,
        }
    }
}
