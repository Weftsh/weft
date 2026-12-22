//! Reports of abuse and takedowns (decision 0089): an address someone reported, read back to the project it is
//! about, what was reported, and what a project taken down says to its team.

use crate::hostname::{OurDomains, PreviewLabel, ProductionLabel};
use crate::ids::{ProjectId, TeamId};
use crate::names::ProjectSlug;
use crate::time::Timestamp;

/// The longest address a report takes.
pub const ADDRESS_MAX: usize = 2048;
/// The most a reporter may say of what they saw.
pub const DETAILS_MAX: usize = 2000;
/// The longest address to answer a reporter at.
pub const CONTACT_MAX: usize = 254;
/// The longest reason a takedown is given.
pub const TAKEDOWN_REASON_MAX: usize = 500;

/// What is wrong with an app, as whoever reports it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReportReason {
    Phishing,
    Malware,
    Spam,
    Other,
}

impl ReportReason {
    pub const ALL: [Self; 4] = [Self::Phishing, Self::Malware, Self::Spam, Self::Other];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Phishing => "phishing",
            Self::Malware => "malware",
            Self::Spam => "spam",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == value.trim().to_ascii_lowercase())
    }

    /// How the report page offers it.
    pub fn offered_as(self) -> &'static str {
        match self {
            Self::Phishing => "Phishing: it asks for passwords, card numbers or codes",
            Self::Malware => "Malware: it downloads something harmful",
            Self::Spam => "Spam",
            Self::Other => "Something else",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    #[error(
        "That is not a web address: give the one in your browser's address bar, such as https://shop.example.com/login"
    )]
    NotAnAddress,
    #[error("{0} is too long: {1} characters at most")]
    TooLong(&'static str, usize),
    #[error("That address is not served here: only apps on this control plane can be reported to it")]
    NotServed,
    #[error("Say what is wrong with it: phishing, malware, spam or other")]
    NoReason,
}

/// An address someone reported: as they gave it (with `https://` before it when they gave none), and its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedAddress {
    pub url: String,
    /// In lower case, with no port, user or trailing dot.
    pub host: String,
}

/// Reads an address as a person pastes it: `https://` or `http://` and a host, or a bare host, and whatever path
/// follows. Anything else (another scheme, a host with no dot, characters no hostname has) is not an address.
pub fn reported_address(raw: &str) -> Result<ReportedAddress, ReportError> {
    let url = raw.trim();
    if url.len() > ADDRESS_MAX {
        return Err(ReportError::TooLong("The address", ADDRESS_MAX));
    }
    let lower = url.to_ascii_lowercase();
    let schemed = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    let rest = schemed.unwrap_or(&lower);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host_port.split(':').next().unwrap_or_default().trim_end_matches('.');
    let hostname = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    if host.is_empty() || !host.contains('.') || !host.chars().all(hostname) || host.contains("..") {
        return Err(ReportError::NotAnAddress);
    }
    let url = if schemed.is_some() { url.to_owned() } else { format!("https://{url}") };
    Ok(ReportedAddress { url, host: host.to_owned() })
}

/// The project a name on Weft's own domains belongs to, by its scope: `<project>-<scope>.<platform>` or
/// `<branch>--<project>-<scope>.<previews>` (decision 0195). A custom domain is looked up among the projects'
/// own; anything else belongs to none. The scope alone identifies the project; the name is for people.
pub fn project_scoped_by(host: &str, ours: OurDomains<'_>) -> Option<(ProjectSlug, String)> {
    if let Some(label) = PreviewLabel::from_host(host, ours.previews) {
        return Some((label.project, label.scope));
    }
    let label = ProductionLabel::from_host(host, ours.platform)?;
    Some((label.project, label.scope))
}

/// The project name a Weft host carries, when the host is one of ours. Prefer [`project_scoped_by`] when
/// looking the project up: two teams may share a name.
pub fn project_named_by(host: &str, ours: OurDomains<'_>) -> Option<ProjectSlug> {
    project_scoped_by(host, ours).map(|(project, _)| project)
}

/// What a reporter said of it, trimmed, within [`DETAILS_MAX`].
pub fn report_details(raw: &str) -> Result<String, ReportError> {
    let details = raw.trim();
    if details.chars().count() > DETAILS_MAX {
        return Err(ReportError::TooLong("What you saw", DETAILS_MAX));
    }
    Ok(details.to_owned())
}

/// Where to answer the reporter, if they gave anywhere, within [`CONTACT_MAX`].
pub fn report_contact(raw: Option<&str>) -> Result<Option<String>, ReportError> {
    let Some(contact) = raw.map(str::trim).filter(|c| !c.is_empty()) else { return Ok(None) };
    if contact.len() > CONTACT_MAX {
        return Err(ReportError::TooLong("The address to answer you at", CONTACT_MAX));
    }
    Ok(Some(contact.to_owned()))
}

/// Who made a report: someone who saw the app, or the reputation check, which files what it takes down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reporter {
    Someone,
    Check,
}

impl Reporter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Someone => "someone",
            Self::Check => "check",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Someone, Self::Check].into_iter().find(|by| by.as_str() == value)
    }
}

/// A report as it was made, about the project its address belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReport {
    pub address: ReportedAddress,
    pub project: ProjectId,
    pub team: TeamId,
    pub reason: ReportReason,
    pub details: String,
    pub contact: Option<String>,
    pub by: Reporter,
}

/// Where a report stands: waiting for the operator, closed by a takedown, or closed with nothing done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportState {
    Open,
    TakenDown,
    Dismissed,
}

impl ReportState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::TakenDown => "taken_down",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Open, Self::TakenDown, Self::Dismissed].into_iter().find(|state| state.as_str() == value)
    }
}

/// What one report said, besides its reason: where, in what words, and where to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub url: String,
    pub details: String,
    pub contact: Option<String>,
    pub at: Timestamp,
}

/// How many of the reports counted on an open one keep what they said: the first of them, and as many of the latest.
pub const FIRST_KEPT: usize = 5;
pub const LATEST_KEPT: usize = 5;

/// A report, counted again each time the same project is reported for the same reason while it is open: the address
/// and what was said are the first report's, and `later` holds what others after it said, newest last. An app's owner may
/// well be the first to report it, in words that say nothing, so what a victim writes later is what the operator needs;
/// and as they may also write once a victim has, no later report takes the place of the first few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub id: String,
    pub address: ReportedAddress,
    pub project: ProjectId,
    pub team: TeamId,
    pub reason: ReportReason,
    pub details: String,
    pub contact: Option<String>,
    pub by: Reporter,
    pub times: u32,
    pub first_at: Timestamp,
    pub last_at: Timestamp,
    pub state: ReportState,
    pub later: Vec<Said>,
    /// The name its project had, once its team deleted it: a report is the operator's record, and outlives the app.
    pub deleted_as: Option<ProjectSlug>,
}

impl Report {
    /// Keeps what a report counted on this one said, once however often it is said: the first [`FIRST_KEPT`] for as long
    /// as this one is open, and the latest [`LATEST_KEPT`].
    pub fn keep(&mut self, said: Said) {
        let same = |url: &str, details: &str, contact: Option<&str>| {
            url == said.url && details == said.details && contact == said.contact.as_deref()
        };
        let kept = self.later.iter().any(|kept| same(&kept.url, &kept.details, kept.contact.as_deref()));
        if kept || same(&self.address.url, &self.details, self.contact.as_deref()) {
            return;
        }
        if self.later.len() >= FIRST_KEPT + LATEST_KEPT {
            self.later.remove(FIRST_KEPT);
        }
        self.later.push(said);
    }
}

/// Who took a project down: the operator, or the reputation check on a listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakenDownBy {
    Operator,
    Check,
}

impl TakenDownBy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Operator => "operator",
            Self::Check => "check",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Operator, Self::Check].into_iter().find(|by| by.as_str() == value)
    }

    fn words(self) -> &'static str {
        match self {
            Self::Operator => "this control plane's operator",
            Self::Check => "this control plane's reputation check",
        }
    }
}

/// A project taken down: by whom, why and when. Its names are out of DNS and its routes out of every routing table
/// while it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Takedown {
    pub project: ProjectId,
    pub by: TakenDownBy,
    pub reason: String,
    pub at: Timestamp,
}

impl Takedown {
    /// "taken down by this control plane's operator: Phishing for a bank's customers".
    pub fn said(&self) -> String {
        format!("taken down by {}: {}", self.by.words(), self.reason)
    }

    /// What a deploy, or anything else that would put `name` back on the web, is refused with.
    pub fn refusal(&self, name: &str) -> String {
        format!(
            "{name} was {}. Its names are out of DNS and its servers do not run it; ask this control plane's \
             operator if you think this is wrong.",
            self.said()
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakedownError {
    #[error("give a reason: the project's team is shown it")]
    NoReason,
    #[error("the reason is too long: {TAKEDOWN_REASON_MAX} characters at most")]
    TooLong,
}

/// A takedown's reason, trimmed: never empty, since the team is shown it, and within [`TAKEDOWN_REASON_MAX`].
pub fn takedown_reason(raw: &str) -> Result<String, TakedownError> {
    let reason = raw.trim();
    if reason.is_empty() {
        return Err(TakedownError::NoReason);
    }
    if reason.chars().count() > TAKEDOWN_REASON_MAX {
        return Err(TakedownError::TooLong);
    }
    Ok(reason.to_owned())
}

#[cfg(test)]
#[path = "abuse_tests.rs"]
mod tests;
