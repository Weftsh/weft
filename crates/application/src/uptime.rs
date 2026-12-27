//! Uptime checks of each project's production (decision 0055, `specs/tla/Uptime.tla`): the control plane checks
//! every production once a minute from outside, as a visitor reaches it, and tells the team once when it goes down
//! and once when it comes back, in its activity log. Every control plane runs the checks with no lock between
//! them: a minute's check is claimed in the store before it is made, and its result moves the standing there.

use weft_domain::{
    Activity, Check, DOWN_AFTER, KEPT_UPTIME_CHECKS, Project, ProjectId, Timestamp, UptimeChange, answered,
    check_minute, in_minutes, production_host, resolve_alert_prefs,
};
use weft_ports::{
    AbuseStoreError, ActivityStore, ActivityStoreError, AlertStore, AlertStoreError, Clock, DeploymentStore,
    DeploymentStoreError, DomainStoreError, ProjectStore, ProjectStoreError, Recorded, ServerStoreError,
    TellsOfUptime, UptimeProbe, UptimeRecord, UptimeStore, UptimeStoreError, Word,
};

use crate::uptime_mail::{self, MailCtx};

/// Who an uptime entry in the activity log is from.
pub const UPTIME: &str = "weft";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UptimeError {
    #[error("uptime cannot be read right now: {0}")]
    Unavailable(String),
}

macro_rules! unavailable_from {
    ($($error:ty),*) => {$(
        impl From<$error> for UptimeError {
            fn from(error: $error) -> Self {
                Self::Unavailable(error.to_string())
            }
        }
    )*};
}

unavailable_from!(
    UptimeStoreError,
    ProjectStoreError,
    DeploymentStoreError,
    ActivityStoreError,
    AlertStoreError,
    AbuseStoreError,
    DomainStoreError,
    ServerStoreError
);

/// One check made: what it found, and the change it made, if any (already in the activity log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub check: Check,
    pub change: Option<UptimeChange>,
}

/// A minute's check of a project, which nobody else makes from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claimed {
    minute: u64,
    at: Timestamp,
}

/// What a claimed check found, and where it asked, still to be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    url: String,
    check: Check,
}

/// Where a project's production is served besides its name on the platform's domain: its verified custom domain, when
/// it has one. Uptime checks production where visitors are sent, so a platform name that does not answer (no wildcard
/// certificate yet, say) does not make a production that answers on its custom domain look down.
pub trait CanonicalProduction: Send + Sync {
    fn verified_domain(
        &self,
        project: &Project,
    ) -> impl std::future::Future<Output = Result<Option<String>, UptimeError>> + Send;
}

/// No custom domain is ever known verified: production is checked at its name on the platform's domain.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlatformOnly;

impl CanonicalProduction for PlatformOnly {
    async fn verified_domain(&self, _project: &Project) -> Result<Option<String>, UptimeError> {
        Ok(None)
    }
}

/// A project's uptime as `uptime.get` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UptimeReport {
    /// Where production is checked; none while the project has no production, and so nothing is checked.
    pub url: Option<String>,
    /// The standing, the last day's checks and the outages kept.
    pub record: UptimeRecord,
    /// How many of the last day's checks found production up, and how many there were.
    pub answered: (usize, usize),
}

#[derive(Debug)]
pub struct Uptime<'a, P, D, U, C: ?Sized, N: CanonicalProduction = PlatformOnly> {
    pub projects: &'a P,
    pub deployments: &'a D,
    pub store: &'a U,
    pub clock: &'a C,
    /// Production's domain: a project is checked at `https://<project>.<platform domain>/`, unless it has a verified
    /// custom domain.
    pub platform_domain: &'a str,
    /// The verified custom domain production is checked at, when it has one.
    pub canonical: &'a N,
}

pub static PLATFORM_ONLY: PlatformOnly = PlatformOnly;

impl<P, D, U, C, N> Uptime<'_, P, D, U, C, N>
where
    P: ProjectStore,
    D: DeploymentStore,
    U: UptimeStore,
    C: Clock + ?Sized,
    N: CanonicalProduction,
{
    /// Where `project`'s production is checked: its verified custom domain when it has one, else
    /// `https://<project>.<platform domain>/`.
    pub async fn url(&self, project: &Project) -> Result<String, UptimeError> {
        if let Some(domain) = self.canonical.verified_domain(project).await? {
            return Ok(format!("https://{domain}/"));
        }
        Ok(format!(
            "https://{}/",
            production_host(&project.name, &weft_domain::project_scope(&project.id), self.platform_domain)
        ))
    }

    /// Every project with something in production: those a check is due for each minute. A worker-only
    /// Dockerfile project (decision 0206) is skipped: it has no HTTP surface to probe. So is one whose deployment in
    /// production cannot be read, which the store says in its log.
    pub async fn due(&self) -> Result<Vec<Project>, UptimeError> {
        // ast-grep-ignore: every-teams-rows-for-one -- the pass checks the productions of every team.
        let mut due = self.projects.all().await?;
        due.retain(|project| !project.worker_only);
        let ids: Vec<ProjectId> = due.iter().map(|project| project.id.clone()).collect();
        let live = self.deployments.in_production(&ids).await?;
        due.retain(|project| live.contains(&project.id));
        Ok(due)
    }

    /// Checks `project`'s production for the minute in progress, if no control plane has claimed that minute
    /// yet: through `probe`, its result kept and applied to the standing, and a change to it told once to the team,
    /// in one step with it. None if the minute was claimed already. It is `claim`, `look` and `keep`, one after another,
    /// for a caller that has nothing to wait for between them.
    pub async fn check<B: UptimeProbe, A: ActivityStore + AlertStore>(
        &self,
        project: &Project,
        probe: &B,
        activity: &A,
    ) -> Result<Option<Checked>, UptimeError>
    where
        U: TellsOfUptime<A>,
    {
        let Some(claimed) = self.claim(project).await? else { return Ok(None) };
        let looked = self.look(project, claimed, probe).await?;
        self.keep(project, looked, activity).await.map(Some)
    }

    /// Claims the check of `project` for the minute in progress: none if it was claimed already. It asks the store alone.
    pub async fn claim(&self, project: &Project) -> Result<Option<Claimed>, UptimeError> {
        let at = self.clock.now();
        let minute = check_minute(at);
        Ok(self.store.claim(&project.id, minute).await?.then_some(Claimed { minute, at }))
    }

    /// Makes the check that was `claimed`, through `probe`. It asks no store but for where production is served
    /// (`CanonicalProduction`).
    pub async fn look<B: UptimeProbe>(
        &self,
        project: &Project,
        Claimed { minute, at }: Claimed,
        probe: &B,
    ) -> Result<Looked, UptimeError> {
        let url = self.url(project).await?;
        let check = Check { minute, at, found: probe.check(&url).await };
        Ok(Looked { url, check })
    }

    /// Keeps what was found and applies it to the standing, with a change to it told once to the team. It asks the stores
    /// alone, one thing after another.
    pub async fn keep<A: ActivityStore + AlertStore>(
        &self,
        project: &Project,
        Looked { url, check }: Looked,
        activity: &A,
    ) -> Result<Checked, UptimeError>
    where
        U: TellsOfUptime<A>,
    {
        let mut told = None;
        loop {
            match self.store.record(activity, &project.id, &check, told.as_ref()).await? {
                Recorded::Kept(change) => return Ok(Checked { check, change }),
                // Another check applied meanwhile can only have made it another change, told in its own words then.
                Recorded::Untold { change, ever_healthy } => {
                    let word = self.word(project, &url, &check, &change, ever_healthy, activity).await?;
                    told = Some((change, word));
                }
            }
        }
    }

    /// What the team is told of `change`: its entry in the activity log, and its mail when the team's preferences and
    /// decision 0197 allow one.
    async fn word<A: ActivityStore + AlertStore>(
        &self,
        project: &Project,
        url: &str,
        check: &Check,
        change: &UptimeChange,
        ever_healthy: bool,
        activity: &A,
    ) -> Result<Word, UptimeError> {
        let entry = entry(project, url, check, change);
        let team = activity.team_alert_settings(&project.team).await?;
        let prefs = resolve_alert_prefs(&team, project);
        let (deployments, now) = (self.deployments, check.at);
        let ctx = MailCtx { activity, deployments, project, prefs: &prefs, now };
        let mail = uptime_mail::of(&ctx, &entry, change, ever_healthy).await?;
        Ok(Word { entry, mail })
    }

    /// `project`'s uptime: where it is checked, if it is `live`, having something in production, its standing, the last
    /// day's checks and the outages kept.
    pub async fn read(&self, project: &Project, live: bool) -> Result<UptimeReport, UptimeError> {
        let since = check_minute(self.clock.now().minus(KEPT_UPTIME_CHECKS));
        let record = self.store.read(&project.id, since).await?;
        let answered = answered(&record.checks);
        Ok(UptimeReport {
            url: match live {
                true => Some(self.url(project).await?),
                false => None,
            },
            record,
            answered,
        })
    }
}

/// The activity log's entry for a change: production down, with what the newest check found, or back up, after
/// how long.
fn entry(project: &Project, url: &str, check: &Check, change: &UptimeChange) -> Activity {
    let (what, why) = match change {
        UptimeChange::Down { reason, .. } => (
            format!("{}'s production is down [{}]: {reason} from {url}", project.name, project.id),
            format!("{DOWN_AFTER} checks in a row got no answer or a server error"),
        ),
        UptimeChange::Up { down_for, .. } => (
            format!(
                "{}'s production is back up [{}] after {}",
                project.name,
                project.id,
                in_minutes(*down_for)
            ),
            format!("{url} answered {} in {} ms", check.found.reason(), check.found.took_ms()),
        ),
    };
    Activity { team: project.team.clone(), at: check.at, by: UPTIME.to_owned(), what, why, done: true }
}

#[cfg(test)]
#[path = "uptime_tests.rs"]
mod tests;
