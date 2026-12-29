//! Server Hygiene & Patch Status (decision 0212): structured posture a server's agent last reported. You own your
//! server's security; these checks are informational and never promise 0-day protection, EDR, or managed security.

use serde::{Deserialize, Serialize};

use crate::{DiskUse, OneLine, SaidReason, SaidVersion, ServerId, Timestamp};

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
    pub source: OneLine<32>,
    /// How many findings that source named; 0 when none or the source was not run.
    pub findings: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<SaidReason>,
}

/// Whether SSH guessing is blocked on a server, as its guard last said (`ssh::guard`): how many addresses, never which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshGuard {
    pub on: bool,
    pub blocked: u64,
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
    /// Absent where the server's guard has said nothing lately.
    pub ssh_guard: Option<SshGuard>,
    /// Whether a firewall is configured, by its files: what the kernel has loaded takes root to read.
    pub firewall_active: Option<bool>,
    /// Fewest days left on the certificate of any name the server serves; absent when none was read.
    pub tls_cert_expires_in_days: Option<i64>,
    /// How full the disk its data folder is on is; absent from an older agent, or where it could not be read.
    pub disk: Option<DiskUse>,
    pub agent_version: Option<SaidVersion>,
    pub runtime_version: Option<SaidVersion>,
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
    pub ssh_guard: Option<SshGuard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firewall_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_expires_in_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<DiskUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<SaidVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<SaidVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
    pub version_drift: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cve_summary: Option<CveSummary>,
    /// Since when the server has needed attention ([`ServerHygiene::attention_since`]): the store's to fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attention_since: Option<Timestamp>,
}

impl From<&ServerHygiene> for HygieneBody {
    fn from(h: &ServerHygiene) -> Self {
        Self {
            security_updates_pending: h.security_updates_pending,
            updates_pending: h.updates_pending,
            reboot_required: h.reboot_required,
            unattended_upgrades: h.unattended_upgrades,
            ssh_password_auth: h.ssh_password_auth,
            ssh_guard: h.ssh_guard,
            firewall_active: h.firewall_active,
            tls_cert_expires_in_days: h.tls_cert_expires_in_days,
            disk: h.disk,
            agent_version: h.agent_version.clone(),
            runtime_version: h.runtime_version.clone(),
            target_version: h.target_version.clone(),
            version_drift: h.version_drift,
            cve_summary: h.cve_summary.clone(),
            attention_since: None,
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
            ssh_guard: self.ssh_guard,
            firewall_active: self.firewall_active,
            tls_cert_expires_in_days: self.tls_cert_expires_in_days,
            disk: self.disk,
            agent_version: self.agent_version,
            runtime_version: self.runtime_version,
            target_version: self.target_version,
            version_drift: self.version_drift,
            cve_summary: self.cve_summary,
        }
    }
}

/// A check a report must answer before it may read `ok`. One nobody could read is said by name, never taken for good:
/// a server whose waiting updates were never counted is not a patched one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HygieneCheck {
    PatchStatus,
    UnattendedUpgrades,
    SshPasswords,
    Firewall,
}

impl HygieneCheck {
    /// The report's field that answers it, as the API names it.
    #[must_use]
    pub fn field(self) -> &'static str {
        match self {
            Self::PatchStatus => "security_updates_pending",
            Self::UnattendedUpgrades => "unattended_upgrades",
            Self::SshPasswords => "ssh_password_auth",
            Self::Firewall => "firewall_active",
        }
    }

    fn said(self) -> &'static str {
        match self {
            Self::PatchStatus => "patch status",
            Self::UnattendedUpgrades => "unattended-upgrades",
            Self::SshPasswords => "SSH passwords",
            Self::Firewall => "firewall",
        }
    }
}

/// A report read through: what in it needs attention, in words, and the checks it leaves unanswered.
struct Judged {
    attention: Vec<String>,
    unknown: Vec<HygieneCheck>,
}

impl ServerHygiene {
    /// Overall standing: `attention` when any check that ran found something, `ok` only when every [`HygieneCheck`]
    /// was answered and answered well, and `unknown` otherwise. A certificate, a scanner or a version alone never
    /// makes a server `ok`; `reboot_required` has no word for "not known", so it counts only when true.
    #[must_use]
    pub fn standing(&self) -> HygieneStanding {
        let Judged { attention, unknown } = self.judged();
        match (attention.is_empty(), unknown.is_empty()) {
            (false, _) => HygieneStanding::Attention,
            (true, true) => HygieneStanding::Ok,
            (true, false) => HygieneStanding::Unknown,
        }
    }

    /// Since when the server has needed attention, `before` being what its last report left: from the first report that
    /// found something to the next that is `ok`. One that could not read a check settles nothing either way.
    #[must_use]
    pub fn attention_since(&self, before: Option<Timestamp>) -> Option<Timestamp> {
        match self.standing() {
            HygieneStanding::Attention => before.or(Some(self.at)),
            HygieneStanding::Unknown => before,
            HygieneStanding::Ok => None,
        }
    }

    /// The checks this report could not answer, in the order they are said.
    #[must_use]
    pub fn unknown(&self) -> Vec<HygieneCheck> {
        self.judged().unknown
    }

    /// The report in one line, the same wherever a person reads it: what needs attention, then what is not known.
    #[must_use]
    pub fn summary(&self) -> String {
        let Judged { attention, unknown } = self.judged();
        let counted_none =
            (self.security_updates_pending == Some(0)).then(|| "0 security updates".to_owned());
        let found = counted_none.into_iter().chain(attention).collect::<Vec<_>>().join(", ");
        let unknown: Vec<&str> = unknown.into_iter().map(HygieneCheck::said).collect();
        let unknown = match unknown.split_last() {
            None => return found,
            Some((only, [])) => format!("{only} not known"),
            Some((last, rest)) => format!("{} and {last} not known", rest.join(", ")),
        };
        if found.is_empty() { unknown } else { format!("{found} ({unknown})") }
    }

    fn judged(&self) -> Judged {
        // Every field is named and none left to `..`: one added to the report does not compile until it is said here
        // how it counts, so a check cannot be missing from the standing with nobody having decided so.
        let Self {
            server: _,
            at: _,
            security_updates_pending,
            // Ordinary updates are said, and are nobody's emergency.
            updates_pending: _,
            reboot_required,
            unattended_upgrades,
            ssh_password_auth,
            // It counts only beside passwords, which are what is guessed.
            ssh_guard,
            firewall_active,
            tls_cert_expires_in_days,
            disk,
            // The three are read against each other as `version_drift`.
            agent_version: _,
            runtime_version: _,
            target_version: _,
            version_drift,
            cve_summary,
        } = self;
        let mut attention = Vec::new();
        let mut unknown = Vec::new();
        match security_updates_pending {
            None => unknown.push(HygieneCheck::PatchStatus),
            Some(0) => {}
            Some(n) => attention.push(counted(*n, "security update")),
        }
        // One nobody read is no check left unanswered: an older agent says nothing of it.
        attention.extend(disk.iter().flat_map(DiskUse::attention));
        if *reboot_required {
            attention.push("reboot required".to_owned());
        }
        match ssh_password_auth {
            None => unknown.push(HygieneCheck::SshPasswords),
            Some(true) if ssh_guard.is_some_and(|guard| !guard.on) => {
                attention.push("SSH passwords on, guessing not blocked by Weft".to_owned());
            }
            Some(true) => attention.push("SSH passwords on".to_owned()),
            Some(false) => {}
        }
        match firewall_active {
            None => unknown.push(HygieneCheck::Firewall),
            Some(false) => attention.push("no firewall configured".to_owned()),
            Some(true) => {}
        }
        match tls_cert_expires_in_days {
            Some(days) if *days < 0 => attention.push("a TLS certificate has expired".to_owned()),
            Some(days) if *days < TLS_ATTENTION_DAYS => {
                let left = if *days == 1 { "1 day".to_owned() } else { format!("{days} days") };
                attention.push(format!("a TLS certificate expires in {left}"));
            }
            // None left to read, or none kept: a server with no site over HTTPS has none.
            Some(_) | None => {}
        }
        if *version_drift {
            attention.push("version drift".to_owned());
        }
        match unattended_upgrades {
            UnattendedStanding::Unknown => unknown.push(HygieneCheck::UnattendedUpgrades),
            UnattendedStanding::Inactive => attention.push("unattended-upgrades inactive".to_owned()),
            UnattendedStanding::Active => {}
        }
        if let Some(cve) = cve_summary
            && &*cve.source != "none"
            && cve.findings > 0
        {
            attention.push(counted(cve.findings, "CVE finding"));
        }
        Judged { attention, unknown }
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

fn counted(n: u32, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

#[cfg(test)]
#[path = "hygiene_tests.rs"]
mod tests;
