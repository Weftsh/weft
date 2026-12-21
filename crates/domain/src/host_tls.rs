//! Per-host TLS/ACME standing as a server last said it (decision 0210): active, waiting on DNS, or refused.

use serde::{Deserialize, Serialize};

/// One host's TLS/ACME standing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostTls {
    pub host: String,
    /// `active`, `waiting_dns`, or `refused`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_after: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expected: Vec<String>,
}

impl HostTls {
    /// Whether this standing names a concrete ACME or DNS problem for diagnose and domain status.
    pub fn problem(&self) -> Option<&str> {
        match self.state.as_str() {
            "waiting_dns" | "refused" => self.detail.as_deref(),
            _ => None,
        }
    }
}
