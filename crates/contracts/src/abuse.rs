//! Reports of abuse and takedowns on the wire (decision 0089): the operator's view of them, and what a project taken
//! down says on `projects get`.

use serde::{Deserialize, Serialize};
use weft_domain::abuse::{Report, Said, Takedown};

/// `abuse.list`: the reports waiting for the operator, the most recently made first, and every project taken down.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AbuseView {
    #[serde(default)]
    pub reports: Vec<ReportView>,
    #[serde(default)]
    pub taken_down: Vec<TakedownView>,
}

/// An open report: the first one's address and words, counted again each time the same project is reported for
/// the same reason, with what those said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReportView {
    pub id: String,
    /// The address as it was reported.
    pub url: String,
    /// The project it belongs to, and its team.
    pub project: String,
    pub team: String,
    /// `phishing`, `malware`, `spam` or `other`.
    pub reason: String,
    pub details: String,
    /// Where to answer the reporter, if they gave anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    pub times: u32,
    pub first_at: u64,
    pub last_at: u64,
    /// What later reports counted on this one said, the newest last: the first five of them and the latest five, each
    /// once, and none that said what this one did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub later: Vec<SaidView>,
    /// Its team deleted the project since: `project` is the name it had.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// What a later report of the same project for the same reason said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SaidView {
    pub url: String,
    pub details: String,
    /// Where to answer the reporter, if they gave anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    pub at: u64,
}

impl SaidView {
    fn of(said: &Said) -> Self {
        Self {
            url: said.url.clone(),
            details: said.details.clone(),
            contact: said.contact.clone(),
            at: said.at.as_millis(),
        }
    }
}

impl ReportView {
    pub fn of(report: &Report, project: &str) -> Self {
        Self {
            id: report.id.clone(),
            url: report.address.url.clone(),
            project: project.to_owned(),
            team: report.team.to_string(),
            reason: report.reason.as_str().to_owned(),
            details: report.details.clone(),
            contact: report.contact.clone(),
            times: report.times,
            first_at: report.first_at.as_millis(),
            last_at: report.last_at.as_millis(),
            later: report.later.iter().map(SaidView::of).collect(),
            deleted: report.deleted_as.is_some(),
        }
    }
}

/// A project taken down: by whom (`operator`, or `check` for the reputation check), why and when, and all of that in
/// words, as its team is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TakedownView {
    pub project: String,
    pub team: String,
    pub by: String,
    pub reason: String,
    pub at: u64,
    /// "taken down by this control plane's operator: Phishing for a bank's customers".
    pub said: String,
}

impl TakedownView {
    pub fn of(takedown: &Takedown, project: &str, team: &str) -> Self {
        Self {
            project: project.to_owned(),
            team: team.to_owned(),
            by: takedown.by.as_str().to_owned(),
            reason: takedown.reason.clone(),
            at: takedown.at.as_millis(),
            said: takedown.said(),
        }
    }
}

/// `abuse.takedown`'s body: why, which the project's team is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeDown {
    pub reason: String,
}

/// `abuse.restore`: the project put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Restored {
    pub project: String,
}

/// `abuse.dismiss`: the report closed with nothing done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ReportDismissed {
    pub id: String,
}
