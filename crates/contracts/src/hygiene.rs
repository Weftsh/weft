//! Server Hygiene & Patch Status on the wire (decision 0212): what an agent reports and what `servers.list` shows.
//! You own your server's security; this is informational posture, not managed security.

use serde::{Deserialize, Serialize};
use weft_domain::{OneLine, SaidReason, SaidVersion};

use crate::bounded::Name;

/// Agent route that keeps a server's hygiene report.
pub const HYGIENE_ROUTE: (crate::operations::Method, &str) =
    (crate::operations::Method::Post, "/v1/agent/hygiene");

/// Optional informational CVE summary (OSV / Trivy / …). Never blocks a deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CveSummaryView {
    #[schema(value_type = String)]
    pub source: OneLine<32>,
    pub findings: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub note: Option<SaidReason>,
}

/// Body of `POST /v1/agent/hygiene`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HygieneReport {
    pub server: Name,
    pub hygiene: HygienePayload,
}

/// Structured posture checks the agent gathered (read-only). Its words are a server's own, whose key anyone who has the
/// server holds, and everyone who reads the server is shown them: each is cut to a line of its length as it is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HygienePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_updates_pending: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    /// `active`, `inactive`, or `unknown`.
    #[serde(deserialize_with = "weft_domain::cut_to::<64, _, _>")]
    pub unattended_upgrades: String,
    /// `true` when SSH password authentication is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password_auth: Option<bool>,
    /// Whether a firewall is configured on the server (Weft's own table, or ufw enabled), read from its files: the
    /// agent is not root, so it cannot see whether the rules are loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firewall_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_expires_in_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub agent_version: Option<SaidVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub runtime_version: Option<SaidVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cve_summary: Option<CveSummaryView>,
}

/// What `servers.list` shows of a server's hygiene when a fresh report exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HygieneView {
    /// When the agent last reported, in milliseconds since the epoch.
    pub checked_at: u64,
    /// `attention` when a check found something; `ok` only when every check it rests on was answered and answered
    /// well; `unknown` when one could not be read, which `unknown` names.
    pub standing: String,
    /// The checks nobody could read on this server, each by the name of its field here: they are not known to be
    /// good. Left out when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown: Vec<String>,
    /// The report in one line, as `weft servers list` and the dashboard say it: what needs attention, then what is
    /// not known.
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_updates_pending: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    pub unattended_upgrades: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password_auth: Option<bool>,
    /// Whether a firewall is configured on the server (Weft's own table, or ufw enabled), read from its files: the
    /// agent is not root, so it cannot see whether the rules are loaded.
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
        if self.summary.is_empty() {
            return format!("hygiene {}", self.standing);
        }
        format!("hygiene {}: {}", self.standing, self.summary)
    }
}

impl From<weft_domain::ServerHygiene> for HygieneView {
    fn from(h: weft_domain::ServerHygiene) -> Self {
        Self {
            checked_at: h.at.as_millis(),
            standing: h.standing().as_str().to_owned(),
            unknown: h.unknown().into_iter().map(|check| check.field().to_owned()).collect(),
            summary: h.summary(),
            security_updates_pending: h.security_updates_pending,
            updates_pending: h.updates_pending,
            reboot_required: h.reboot_required,
            unattended_upgrades: h.unattended_upgrades.as_str().to_owned(),
            ssh_password_auth: h.ssh_password_auth,
            firewall_active: h.firewall_active,
            tls_cert_expires_in_days: h.tls_cert_expires_in_days,
            agent_version: h.agent_version.map(String::from),
            runtime_version: h.runtime_version.map(String::from),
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
