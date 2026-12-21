//! Uptime checks of each project's production (decision 0055, `specs/tla/Uptime.tla`): the control plane checks
//! every production once a minute from outside, as a visitor reaches it, and tells the team once when it goes down
//! and once when it comes back, in its activity log. Every control plane runs the checks with no lock between
//! them: a minute's check is claimed in the store before it is made, and its result moves the standing there.

use weft_domain::{
    ACME_TLS_GRACE, Activity, Check, DOWN_AFTER, KEPT_UPTIME_CHECKS, Project, RevisionStatus, UptimeChange,
    answered, check_minute, in_minutes, is_tls_issuance_failure, production_host,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, AlertStoreError, Clock, DeploymentStore,
    DeploymentStoreError, ProjectStore, ProjectStoreError, UptimeProbe, UptimeRecord, UptimeStore,
    UptimeStoreError,
};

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
    AlertStoreError
);

/// One check made: what it found, and the change it made, if any (already in the activity log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub check: Check,
    pub change: Option<UptimeChange>,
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

    /// Every project with something in production: those a check is due for each minute.
    pub async fn due(&self) -> Result<Vec<Project>, UptimeError> {
        let mut due = Vec::new();
        for project in self.projects.all().await? {
            if self.deployments.alias(&project.id).await?.current().is_some() {
                due.push(project);
            }
        }
        Ok(due)
    }

    /// Checks `project`'s production for the minute in progress, if no control plane has claimed that minute
    /// yet: through `probe`, its result kept and applied to the standing, and a change to it written once to the
    /// team's activity log. None if the minute was claimed already.
    pub async fn check<B: UptimeProbe, A: ActivityStore + AlertStore>(
        &self,
        project: &Project,
        probe: &B,
        activity: &A,
    ) -> Result<Option<Checked>, UptimeError> {
        let at = self.clock.now();
        let minute = check_minute(at);
        if !self.store.claim(&project.id, minute).await? {
            return Ok(None);
        }
        let url = self.url(project).await?;
        let check = Check { minute, at, found: probe.check(&url).await };
        let change = self.store.record(&project.id, check.clone()).await?;
        if let Some(change) = &change {
            self.tell(project, &url, &check, change, activity).await?;
        }
        Ok(Some(Checked { check, change }))
    }

    /// Writes the activity entry and, when it should be mailed, an outbox row — deferred for first-deploy ACME TLS
    /// failures (decision 0196), withdrawn if production recovers before the grace ends.
    async fn tell<A: ActivityStore + AlertStore>(
        &self,
        project: &Project,
        url: &str,
        check: &Check,
        change: &UptimeChange,
        activity: &A,
    ) -> Result<(), UptimeError> {
        let entry = entry(project, url, check, change);
        match change {
            UptimeChange::Down { reason, since, .. } => {
                if self.defer_tls_alert(project, reason).await? {
                    activity.record(entry.clone()).await?;
                    activity.enqueue_alert(entry, since.plus(ACME_TLS_GRACE)).await?;
                    return Ok(());
                }
                activity.record_alert(entry).await?;
            }
            UptimeChange::Up { .. } => {
                let prefix = format!("{}'s production is down", project.name);
                let withdrawn = activity.withdraw_unsent(&project.team, &prefix).await?;
                if withdrawn > 0 {
                    activity.record(entry).await?;
                } else {
                    activity.record_alert(entry).await?;
                }
            }
        }
        Ok(())
    }

    /// First production only, TLS/certificate failures: the activity log and probe state move at once, but the mail
    /// waits three minutes from the first failed check so ACME can finish issuing.
    async fn defer_tls_alert(&self, project: &Project, reason: &str) -> Result<bool, UptimeError> {
        if !is_tls_issuance_failure(reason) {
            return Ok(false);
        }
        let alias = self.deployments.alias(&project.id).await?;
        if !alias.previous().is_empty() {
            return Ok(false);
        }
        let Some(current) = alias.current() else { return Ok(false) };
        let Some(revision) = self.deployments.revision(&project.id, current).await? else {
            return Ok(false);
        };
        Ok(revision.status == RevisionStatus::Ready)
    }

    /// `project`'s uptime: where it is checked, its standing, the last day's checks and the outages kept.
    pub async fn read(&self, project: &Project) -> Result<UptimeReport, UptimeError> {
        let live = self.deployments.alias(&project.id).await?.current().is_some();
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
            format!("{}'s production is down: {reason} from {url}", project.name),
            format!("{DOWN_AFTER} checks in a row got no answer or a server error"),
        ),
        UptimeChange::Up { down_for, .. } => (
            format!("{}'s production is back up after {}", project.name, in_minutes(*down_for)),
            format!("{url} answered {} in {} ms", check.found.reason(), check.found.took_ms()),
        ),
    };
    Activity { team: project.team.clone(), at: check.at, by: UPTIME.to_owned(), what, why, done: true }
}

#[cfg(test)]
#[path = "uptime_tests.rs"]
mod tests;
