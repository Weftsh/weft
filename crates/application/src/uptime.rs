//! Uptime checks of each project's production (decision 0055, `specs/tla/Uptime.tla`): the control plane checks
//! every production once a minute from outside, as a visitor reaches it, and tells the team once when it goes down
//! and once when it comes back, in its activity log. Every control plane runs the checks with no lock between
//! them: a minute's check is claimed in the store before it is made, and its result moves the standing there.

use weft_domain::{
    Activity, Check, DOWN_AFTER, KEPT_UPTIME_CHECKS, Project, UptimeChange, answered, check_minute,
    in_minutes, production_host,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, DeploymentStore, DeploymentStoreError,
    ProjectStore, ProjectStoreError, UptimeProbe, UptimeRecord, UptimeStore, UptimeStoreError,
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

unavailable_from!(UptimeStoreError, ProjectStoreError, DeploymentStoreError, ActivityStoreError);

/// One check made: what it found, and the change it made, if any (already in the activity log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub check: Check,
    pub change: Option<UptimeChange>,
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
pub struct Uptime<'a, P, D, U, C: ?Sized> {
    pub projects: &'a P,
    pub deployments: &'a D,
    pub store: &'a U,
    pub clock: &'a C,
    /// Production's domain: a project is checked at `https://<project>.<platform domain>/`.
    pub platform_domain: &'a str,
}

impl<P, D, U, C> Uptime<'_, P, D, U, C>
where
    P: ProjectStore,
    D: DeploymentStore,
    U: UptimeStore,
    C: Clock + ?Sized,
{
    /// Where `project`'s production is checked.
    pub fn url(&self, project: &Project) -> String {
        format!("https://{}/", production_host(&project.name, self.platform_domain))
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
        let url = self.url(project);
        let check = Check { minute, at, found: probe.check(&url).await };
        let change = self.store.record(&project.id, check.clone()).await?;
        if let Some(change) = &change {
            activity
                .record_alert(entry(project, &url, &check, change))
                .await
                .map_err(ActivityStoreError::from)?;
        }
        Ok(Some(Checked { check, change }))
    }

    /// `project`'s uptime: where it is checked, its standing, the last day's checks and the outages kept.
    pub async fn read(&self, project: &Project) -> Result<UptimeReport, UptimeError> {
        let live = self.deployments.alias(&project.id).await?.current().is_some();
        let since = check_minute(self.clock.now().minus(KEPT_UPTIME_CHECKS));
        let record = self.store.read(&project.id, since).await?;
        let answered = answered(&record.checks);
        Ok(UptimeReport { url: live.then(|| self.url(project)), record, answered })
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
