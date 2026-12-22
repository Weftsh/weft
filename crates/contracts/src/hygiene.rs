//! Server Hygiene & Patch Status on the wire (decision 0212): what an agent reports and what `servers.list` shows.
//! You own your server's security; this is informational posture, not managed security.

use serde::{Deserialize, Serialize};
use weft_domain::kept;

use crate::bounded::Name;

/// Agent route that keeps a server's hygiene report.
pub const HYGIENE_ROUTE: (crate::operations::Method, &str) =
    (crate::operations::Method::Post, "/v1/agent/hygiene");

/// Optional informational CVE summary (OSV / Trivy / …). Never blocks a deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CveSummaryView {
    pub source: String,
    pub findings: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Body of `POST /v1/agent/hygiene`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HygieneReport {
    pub server: Name,
    #[serde(deserialize_with = "crate::bounded::hygiene")]
    pub hygiene: HygienePayload,
}

/// Structured posture checks the agent gathered (read-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HygienePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_updates_pending: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    /// `active`, `inactive`, or `unknown`.
    pub unattended_upgrades: String,
    /// `true` when SSH password authentication is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password_auth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firewall_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_expires_in_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cve_summary: Option<CveSummaryView>,
}

impl HygienePayload {
    /// The report held to what is kept of one: a word or two for each, and a note to read.
    pub(crate) fn bounded(self) -> Self {
        let word = |said: String| kept(&said, 64);
        let cve_summary = self.cve_summary.map(|c| CveSummaryView {
            source: word(c.source),
            findings: c.findings,
            note: c.note.map(|note| kept(&note, 500)),
        });
        Self {
            unattended_upgrades: word(self.unattended_upgrades),
            agent_version: self.agent_version.map(word),
            runtime_version: self.runtime_version.map(word),
            cve_summary,
            ..self
        }
    }
}

/// What `servers.list` shows of a server's hygiene when a fresh report exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HygieneView {
    /// When the agent last reported, in milliseconds since the epoch.
    pub checked_at: u64,
    /// `ok`, `attention`, or `unknown`.
    pub standing: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_updates_pending: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    pub unattended_upgrades: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password_auth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firewall_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_expires_in_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
    pub version_drift: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cve_summary: Option<CveSummaryView>,
}

impl HygieneView {
    /// One short line for the CLI under the server row.
    #[must_use]
    pub fn said(&self) -> String {
        let mut parts = Vec::new();
        if let Some(n) = self.security_updates_pending {
            parts.push(if n == 1 { "1 security update".to_owned() } else { format!("{n} security updates") });
        }
        if self.reboot_required {
            parts.push("reboot required".to_owned());
        }
        if self.version_drift {
            parts.push("version drift".to_owned());
        }
        if parts.is_empty() {
            format!("hygiene {}", self.standing)
        } else {
            format!("hygiene {}: {}", self.standing, parts.join(", "))
        }
    }
}

impl From<weft_domain::ServerHygiene> for HygieneView {
    fn from(h: weft_domain::ServerHygiene) -> Self {
        Self {
            checked_at: h.at.as_millis(),
            standing: h.standing().as_str().to_owned(),
            security_updates_pending: h.security_updates_pending,
            updates_pending: h.updates_pending,
            reboot_required: h.reboot_required,
            unattended_upgrades: h.unattended_upgrades.as_str().to_owned(),
            ssh_password_auth: h.ssh_password_auth,
            firewall_active: h.firewall_active,
            tls_cert_expires_in_days: h.tls_cert_expires_in_days,
            agent_version: h.agent_version,
            runtime_version: h.runtime_version,
            target_version: h.target_version,
            version_drift: h.version_drift,
            cve_summary: h.cve_summary.map(|c| CveSummaryView {
                source: c.source,
                findings: c.findings,
                note: c.note,
            }),
        }
    }
}
