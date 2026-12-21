//! Reports of abuse and takedowns (decision 0089): a report taken from anyone about an app this control plane serves,
//! the operator's view of them, and taking a project down and putting it back. The reputation check is
//! `abuse_check`.

use std::collections::BTreeMap;

use weft_domain::abuse::{
    NewReport, Report, ReportError, ReportReason, Reporter, Takedown, TakedownError, TakenDownBy,
    project_scoped_by, report_contact, report_details, reported_address, takedown_reason,
};
use weft_domain::{Activity, OurDomains, Project, ProjectId, ProjectSlug, TeamId};
use weft_ports::{
    AbuseStore, AbuseStoreError, ActivityStore, ActivityStoreError, AlertStore, Clock, DomainStore,
    DomainStoreError, Ids, ProjectStore, ProjectStoreError, ReputationError,
};

/// Who the activity log names for a takedown or a restore the operator made.
pub const OPERATOR: &str = "operator";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AbuseError {
    #[error("{0}")]
    Report(#[from] ReportError),
    #[error("{0}")]
    Takedown(#[from] TakedownError),
    #[error("no project called {0}")]
    NoProject(String),
    #[error("no open report {0}: it was dealt with already, or never made")]
    NoReport(String),
    #[error("{0} is not taken down")]
    NotDown(String),
    #[error("{0}")]
    Reputation(#[from] ReputationError),
    #[error("reports and takedowns are unavailable right now: {0}")]
    Unavailable(String),
}

macro_rules! unavailable_from {
    ($($error:ty),+) => {
        $(impl From<$error> for AbuseError {
            fn from(error: $error) -> Self {
                Self::Unavailable(error.to_string())
            }
        })+
    };
}
unavailable_from!(AbuseStoreError, ProjectStoreError, DomainStoreError, ActivityStoreError);

/// A report as the form or a program sent it, read by [`Abuse::report`].
#[derive(Debug, Clone, Copy)]
pub struct RawReport<'r> {
    pub address: &'r str,
    pub reason: &'r str,
    pub details: &'r str,
    pub contact: Option<&'r str>,
}

/// An open report, with the name of the project it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportOf {
    pub report: Report,
    pub project: ProjectSlug,
}

/// A project taken down, with its name and team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakedownOf {
    pub takedown: Takedown,
    pub project: ProjectSlug,
    pub team: TeamId,
}

/// What the operator sees: the open reports, the most recently made first, and the projects taken down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AbuseOverview {
    pub reports: Vec<ReportOf>,
    pub taken_down: Vec<TakedownOf>,
}

#[derive(Debug)]
pub struct Abuse<'a, A, P, D, V, C: ?Sized, I: ?Sized> {
    pub store: &'a A,
    pub projects: &'a P,
    pub domains: &'a D,
    pub activity: &'a V,
    pub clock: &'a C,
    pub ids: &'a I,
    pub ours: OurDomains<'a>,
}

impl<A, P, D, V, C, I> Abuse<'_, A, P, D, V, C, I>
where
    A: AbuseStore,
    P: ProjectStore,
    D: DomainStore,
    V: ActivityStore + AlertStore,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
{
    /// Takes a report from anyone: refused unless its address is an app this control plane serves. A report about a
    /// project already taken down is answered as taken, and kept nowhere: there is nothing more to do. The report as
    /// it now stands, counted on the open one for the same project and reason if there is one.
    pub async fn report(&self, raw: RawReport<'_>) -> Result<Option<Report>, AbuseError> {
        let address = reported_address(raw.address)?;
        let reason = ReportReason::parse(raw.reason).ok_or(ReportError::NoReason)?;
        let details = report_details(raw.details)?;
        let contact = report_contact(raw.contact)?;
        let project = self.served_at(&address.host).await?.ok_or(ReportError::NotServed)?;
        if self.store.takedown_of(&project.id).await?.is_some() {
            return Ok(None);
        }
        let report = NewReport {
            address,
            project: project.id,
            team: project.team,
            reason,
            details,
            contact,
            by: Reporter::Someone,
        };
        Ok(Some(self.store.report(report, &self.ids.next("abr"), self.clock.now()).await?))
    }

    /// The project a host belongs to: a scoped name on Weft's own domains, or a custom domain a project has.
    async fn served_at(&self, host: &str) -> Result<Option<Project>, AbuseError> {
        if let Some((slug, scope)) = project_scoped_by(host, self.ours) {
            let Some(project) = self.projects.by_scope(&scope).await? else {
                return Ok(None);
            };
            return Ok((project.name == slug).then_some(project));
        }
        let domains = self.domains.all().await?;
        let Some((_, id)) = domains.into_iter().find(|(domain, _)| domain.as_str() == host) else {
            return Ok(None);
        };
        Ok(self.projects.by_id(&id).await?)
    }

    /// The open reports and the projects taken down, each with its project's name.
    pub async fn overview(&self) -> Result<AbuseOverview, AbuseError> {
        let projects: BTreeMap<ProjectId, Project> =
            self.projects.all().await?.into_iter().map(|p| (p.id.clone(), p)).collect();
        let reports = self.store.open_reports().await?.into_iter().filter_map(|report| {
            let project = projects.get(&report.project)?.name.clone();
            Some(ReportOf { report, project })
        });
        let taken_down = self.store.taken_down().await?.into_iter().filter_map(|takedown| {
            let project = projects.get(&takedown.project)?;
            Some(TakedownOf { project: project.name.clone(), team: project.team.clone(), takedown })
        });
        Ok(AbuseOverview { reports: reports.collect(), taken_down: taken_down.collect() })
    }

    /// The operator takes a project down: its names leave DNS and its routes every routing table from the next pass,
    /// its open reports close, and its team sees why in its activity. The takedown, with the project's name and team.
    pub async fn take_down(&self, name: &str, reason: &str) -> Result<TakedownOf, AbuseError> {
        let reason = takedown_reason(reason)?;
        let project = self.project_named(name).await?;
        let takedown =
            Takedown { project: project.id.clone(), by: TakenDownBy::Operator, reason, at: self.clock.now() };
        self.store.take_down(&takedown).await?;
        let what = format!("took {} down", project.name);
        self.log(&project, what, takedown.said()).await?;
        Ok(TakedownOf { takedown, project: project.name, team: project.team })
    }

    /// The operator puts a project back; from then the reputation check leaves it alone. The project put back.
    pub async fn restore(&self, name: &str) -> Result<Project, AbuseError> {
        let project = self.project_named(name).await?;
        if !self.store.restore(&project.id).await? {
            return Err(AbuseError::NotDown(project.name.to_string()));
        }
        let what = format!("put {} back", project.name);
        self.log(&project, what, "this control plane's operator restored it".to_owned()).await?;
        Ok(project)
    }

    /// The operator closes a report with nothing done.
    pub async fn dismiss(&self, id: &str) -> Result<(), AbuseError> {
        match self.store.dismiss(id).await? {
            true => Ok(()),
            false => Err(AbuseError::NoReport(id.to_owned())),
        }
    }

    async fn project_named(&self, name: &str) -> Result<Project, AbuseError> {
        let missing = || AbuseError::NoProject(name.to_owned());
        let slug = ProjectSlug::parse(name.trim()).map_err(|_| missing())?;
        self.projects.named(&slug).await?.ok_or_else(missing)
    }

    async fn log(&self, project: &Project, what: String, why: String) -> Result<(), AbuseError> {
        let entry = Activity {
            team: project.team.clone(),
            at: self.clock.now(),
            by: OPERATOR.to_owned(),
            what,
            why,
            done: true,
        };
        Ok(self.activity.record_alert(entry).await.map_err(ActivityStoreError::from)?)
    }
}

/// What a deploy of `project`, or anything else that would put it back on the web, is refused with while it is
/// taken down.
pub async fn takedown_refusal<A: AbuseStore>(
    store: &A,
    project: &Project,
) -> Result<Option<String>, AbuseError> {
    let takedown = store.takedown_of(&project.id).await?;
    Ok(takedown.map(|t| t.refusal(project.name.as_str())))
}

#[cfg(test)]
#[path = "abuse_tests.rs"]
mod tests;
