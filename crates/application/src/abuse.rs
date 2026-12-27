//! Reports of abuse and takedowns (decision 0089): a report taken from anyone about an app this control plane serves,
//! the operator's view of them, and taking a project down and putting it back. The reputation check is
//! `abuse_check`.

use std::collections::BTreeMap;

use weft_domain::abuse::{
    NewReport, Report, ReportError, ReportReason, Reporter, Takedown, TakedownError, TakenDownBy,
    project_scoped_by, report_contact, report_details, reported_address, takedown_reason,
};
use weft_domain::{Activity, CustomDomain, OurDomains, Project, ProjectId, ProjectSlug, TeamId};
use weft_ports::{
    AbuseStore, AbuseStoreError, ActivityStore, ActivityStoreError, AlertStore, Clock, DomainStore,
    DomainStoreError, Ids, ProjectStore, ProjectStoreError, ReputationError, TellsOfTakedowns, Word,
};

/// Who the activity log names for a takedown or a restore the operator made.
pub const OPERATOR: &str = "operator";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AbuseError {
    #[error("{0}")]
    Report(#[from] ReportError),
    #[error("{0}")]
    Takedown(#[from] TakedownError),
    #[error(
        "no project is {0}: name it by its address, by its team and name (`team_acme/shop`), or by its id"
    )]
    NoProject(String),
    /// Two teams may both have a `shop` (decision 0195): the operator says whose they mean.
    #[error("{} teams have a {name}: say whose, as {}", .teams.len(), whose(.name, .teams))]
    Ambiguous { name: ProjectSlug, teams: Vec<TeamId> },
    #[error("no open report {0}: it was dealt with already, or never made")]
    NoReport(String),
    #[error("{0} is not taken down")]
    NotDown(String),
    #[error("{0}")]
    Reputation(#[from] ReputationError),
    #[error("reports and takedowns are unavailable right now: {0}")]
    Unavailable(String),
}

/// `team_a/shop or team_b/shop`: each project of a name, as the operator may name it.
fn whose(name: &ProjectSlug, teams: &[TeamId]) -> String {
    let each: Vec<String> = teams.iter().map(|team| format!("{team}/{name}")).collect();
    each.join(" or ")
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

/// An open report, with the name of the project it is about: the one it had, when its team has deleted it.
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
    A: TellsOfTakedowns<V>,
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
        let Ok(domain) = CustomDomain::parse(host, &[]) else { return Ok(None) };
        let Some(id) = self.domains.holder(&domain).await? else { return Ok(None) };
        Ok(self.projects.by_id(&id).await?)
    }

    /// The open reports and the projects taken down, each with its project's name. A report of a project its team has
    /// deleted since stays until the operator closes it, so an app made again under a new id is not a first offence.
    pub async fn overview(&self) -> Result<AbuseOverview, AbuseError> {
        let projects: BTreeMap<ProjectId, Project> =
            // ast-grep-ignore: every-teams-rows-for-one -- the operator's overview, of every team.
            self.projects.all().await?.into_iter().map(|p| (p.id.clone(), p)).collect();
        let reports = self.store.open_reports().await?.into_iter().filter_map(|report| {
            let live = projects.get(&report.project).map(|project| project.name.clone());
            let project = live.or_else(|| report.deleted_as.clone())?;
            Some(ReportOf { report, project })
        });
        // ast-grep-ignore: every-teams-rows-for-one -- the operator's overview, of every team.
        let taken_down = self.store.taken_down().await?.into_iter().filter_map(|takedown| {
            let project = projects.get(&takedown.project)?;
            Some(TakedownOf { project: project.name.clone(), team: project.team.clone(), takedown })
        });
        Ok(AbuseOverview { reports: reports.collect(), taken_down: taken_down.collect() })
    }

    /// The operator takes a project down: its names leave DNS and its routes every routing table from the next pass,
    /// its open reports close, and its team sees why in its activity. The takedown, with the project's name and team.
    /// `said` is how the operator names it: see [`Self::meant`].
    pub async fn take_down(&self, said: &str, reason: &str) -> Result<TakedownOf, AbuseError> {
        let reason = takedown_reason(reason)?;
        let project = self.meant(said).await?;
        let takedown =
            Takedown { project: project.id.clone(), by: TakenDownBy::Operator, reason, at: self.clock.now() };
        self.store.take_down(&takedown).await?;
        let entry = self.entry(&project, format!("took {} down", project.name), takedown.said());
        // ast-grep-ignore: entry-written-apart -- the operator sees the error; asking again writes it.
        self.activity.record_alert(entry).await.map_err(ActivityStoreError::from)?;
        Ok(TakedownOf { takedown, project: project.name, team: project.team })
    }

    /// The operator puts a project back; from then the reputation check leaves it alone. The project put back.
    pub async fn restore(&self, said: &str) -> Result<Project, AbuseError> {
        let project = self.meant(said).await?;
        let what = format!("put {} back", project.name);
        let entry = self.entry(&project, what, "this control plane's operator restored it".to_owned());
        if !self.store.restore(self.activity, &project.id, &Word::mailed(entry)).await? {
            return Err(AbuseError::NotDown(project.name.to_string()));
        }
        Ok(project)
    }

    /// The operator closes a report with nothing done.
    pub async fn dismiss(&self, id: &str) -> Result<(), AbuseError> {
        match self.store.dismiss(id).await? {
            true => Ok(()),
            false => Err(AbuseError::NoReport(id.to_owned())),
        }
    }

    /// The project the operator means by `said`: an address it is served at, as a report names it; its team and name,
    /// `team_acme/shop`; its id; or its name alone, while only one team has a project of that name. Taking the first
    /// project of a name would take an honest team's app down and leave the one reported up.
    async fn meant(&self, said: &str) -> Result<Project, AbuseError> {
        let said = said.trim();
        let missing = || AbuseError::NoProject(said.to_owned());
        if let Some((team, name)) = said.split_once('/')
            && let (Ok(team), Ok(name)) = (TeamId::parse(team), ProjectSlug::parse(name))
        {
            return self.projects.find(&team, &name).await?.ok_or_else(missing);
        }
        if let Ok(address) = reported_address(said) {
            return self.served_at(&address.host).await?.ok_or_else(missing);
        }
        if said.starts_with("prj_") {
            let id = ProjectId::parse(said).map_err(|_| missing())?;
            return self.projects.by_id(&id).await?.ok_or_else(missing);
        }
        let name = ProjectSlug::parse(said).map_err(|_| missing())?;
        // ast-grep-ignore: every-teams-rows-for-one -- the operator names a project and no team.
        let mut of_name = self.projects.all().await?;
        of_name.retain(|project| project.name == name);
        if of_name.len() > 1 {
            let teams = of_name.into_iter().map(|project| project.team).collect();
            return Err(AbuseError::Ambiguous { name, teams });
        }
        of_name.pop().ok_or_else(missing)
    }

    fn entry(&self, project: &Project, what: String, why: String) -> Activity {
        let (team, at) = (project.team.clone(), self.clock.now());
        Activity { team, at, by: OPERATOR.to_owned(), what, why, done: true }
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
