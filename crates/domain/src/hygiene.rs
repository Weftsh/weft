//! Server Hygiene & Patch Status (decision 0212): structured posture a server's agent last reported. You own your
//! server's security; these checks are informational and never promise 0-day protection, EDR, or managed security.

use serde::{Deserialize, Serialize};

use crate::{ServerId, Timestamp};

/// How long a hygiene report stays fresh on `servers.list` (twice the agent's usual full send).
pub const FRESH_MS: u64 = 2 * 60 * 60_000;

/// Days of TLS life left that still count as attention (router renews earlier; this is a host signal).
pub const TLS_ATTENTION_DAYS: i64 = 14;

/// Standing of the whole report, or of one check, as the dashboard and CLI say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HygieneStanding {
    Ok,
    Attention,
    Unknown,
}

impl HygieneStanding {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Attention => "attention",
            Self::Unknown => "unknown",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "ok" => Some(Self::Ok),
            "attention" => Some(Self::Attention),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// How `unattended-upgrades` looked when checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnattendedStanding {
    Active,
    Inactive,
    Unknown,
}

impl UnattendedStanding {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
            Self::Unknown => "unknown",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "active" => Some(Self::Active),
            "inactive" => Some(Self::Inactive),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// Optional informational CVE summary from an external scanner (OSV, Trivy, …). Never blocks a deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CveSummary {
    /// Where the summary came from (`osv`, `trivy`, `none`, …).
    pub source: String,
    /// How many findings that source named; 0 when none or the source was not run.
    pub findings: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One server's last hygiene report. `server` and `at` live in store columns; the JSON body is [`HygieneBody`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerHygiene {
    pub server: ServerId,
    pub at: Timestamp,
    pub security_updates_pending: Option<u32>,
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    pub unattended_upgrades: UnattendedStanding,
    /// `Some(true)` when password authentication is enabled (attention); `Some(false)` when disabled.
    pub ssh_password_auth: Option<bool>,
    pub firewall_active: Option<bool>,
    /// Fewest days left on any certificate the router keeps; absent when none were found.
    pub tls_cert_expires_in_days: Option<i64>,
    pub agent_version: Option<String>,
    pub runtime_version: Option<String>,
    /// The release the control plane moves agents to; filled when the list is built.
    pub target_version: Option<String>,
    pub version_drift: bool,
    pub cve_summary: Option<CveSummary>,
}

/// What Postgres keeps in `server_hygiene.body` (decision 0212): every check, without `server` / `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HygieneBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_updates_pending: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates_pending: Option<u32>,
    pub reboot_required: bool,
    pub unattended_upgrades: UnattendedStanding,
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
    pub cve_summary: Option<CveSummary>,
}

impl From<&ServerHygiene> for HygieneBody {
    fn from(h: &ServerHygiene) -> Self {
        Self {
            security_updates_pending: h.security_updates_pending,
            updates_pending: h.updates_pending,
            reboot_required: h.reboot_required,
            unattended_upgrades: h.unattended_upgrades,
            ssh_password_auth: h.ssh_password_auth,
            firewall_active: h.firewall_active,
            tls_cert_expires_in_days: h.tls_cert_expires_in_days,
            agent_version: h.agent_version.clone(),
            runtime_version: h.runtime_version.clone(),
            target_version: h.target_version.clone(),
            version_drift: h.version_drift,
            cve_summary: h.cve_summary.clone(),
        }
    }
}

impl HygieneBody {
    /// Rebuilds a report with the row's `server` and `at`.
    #[must_use]
    pub fn into_report(self, server: ServerId, at: Timestamp) -> ServerHygiene {
        ServerHygiene {
            server,
            at,
            security_updates_pending: self.security_updates_pending,
            updates_pending: self.updates_pending,
            reboot_required: self.reboot_required,
            unattended_upgrades: self.unattended_upgrades,
            ssh_password_auth: self.ssh_password_auth,
            firewall_active: self.firewall_active,
            tls_cert_expires_in_days: self.tls_cert_expires_in_days,
            agent_version: self.agent_version,
            runtime_version: self.runtime_version,
            target_version: self.target_version,
            version_drift: self.version_drift,
            cve_summary: self.cve_summary,
        }
    }
}

impl ServerHygiene {
    /// Overall standing from host posture checks that actually ran. Agent/runtime version and a default
    /// `cve_summary` with `source: "none"` do not count; `reboot_required` counts only when true. Unknown when
    /// nothing of the host was readable.
    #[must_use]
    pub fn standing(&self) -> HygieneStanding {
        let mut known = 0u32;
        let mut attention = false;
        if let Some(n) = self.security_updates_pending {
            known += 1;
            attention |= n > 0;
        }
        if self.updates_pending.is_some() {
            known += 1;
        }
        if self.reboot_required {
            known += 1;
            attention = true;
        }
        match self.unattended_upgrades {
            UnattendedStanding::Unknown => {}
            UnattendedStanding::Active => known += 1,
            UnattendedStanding::Inactive => {
                known += 1;
                attention = true;
            }
        }
        if let Some(passwords) = self.ssh_password_auth {
            known += 1;
            attention |= passwords;
        }
        if let Some(active) = self.firewall_active {
            known += 1;
            attention |= !active;
        }
        if let Some(days) = self.tls_cert_expires_in_days {
            known += 1;
            attention |= days < TLS_ATTENTION_DAYS;
        }
        if self.version_drift {
            attention = true;
        }
        if let Some(cve) = &self.cve_summary
            && cve.source != "none"
        {
            known += 1;
            attention |= cve.findings > 0;
        }
        if known == 0 {
            HygieneStanding::Unknown
        } else if attention {
            HygieneStanding::Attention
        } else {
            HygieneStanding::Ok
        }
    }

    /// Whether two versions name the same release (strip a leading `v`).
    #[must_use]
    pub fn versions_differ(running: &str, target: &str) -> bool {
        fn strip(v: &str) -> &str {
            v.strip_prefix('v').unwrap_or(v).trim()
        }
        !running.is_empty() && !target.is_empty() && strip(running) != strip(target)
    }

    /// Fills `target_version` and `version_drift` from the control plane's release.
    #[must_use]
    pub fn with_target(mut self, target: &str) -> Self {
        let target = target.trim();
        if target.is_empty() {
            return self;
        }
        self.target_version = Some(target.to_owned());
        let agent = self.agent_version.as_deref().unwrap_or("");
        let runtime = self.runtime_version.as_deref().unwrap_or("");
        self.version_drift = Self::versions_differ(agent, target)
            || (!runtime.is_empty() && Self::versions_differ(runtime, target));
        self
    }
}

#[cfg(test)]
#[path = "hygiene_tests.rs"]
mod tests;
