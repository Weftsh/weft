//! Which teams still run an app on Weft, each said once a UTC day (decision 0028, `specs/tla/TeamActive.tla`). Every
//! control plane looks, with no lock between them: a team's day is taken in the store in one step before anything is
//! sent, so whoever took it sends, and nobody else that day.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use weft_domain::{
    EnvTarget, IdempotencyScope, KEY_KEPT_FOR, Project, ProjectId, ServerId, ServerRecord, TeamId, Timestamp,
};
use weft_ports::{
    AbuseStore, AbuseStoreError, BillingStore, BillingStoreError, Clock, DeploymentStore,
    DeploymentStoreError, IdempotencyStore, IdempotencyStoreError, ProjectStore, ProjectStoreError,
    ServerStore, ServerStoreError, Taken,
};

/// A server that has not called for this long runs nothing any more: one switched off keeps its apps' production.
const CALLED_WITHIN: Duration = Duration::from_secs(24 * 3600);

/// Why nothing is known of any team, or one's day was not taken: they are looked at again the next time.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TeamActiveError {
    #[error(transparent)]
    Projects(#[from] ProjectStoreError),
    #[error(transparent)]
    Deployments(#[from] DeploymentStoreError),
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
    #[error(transparent)]
    TakenDown(#[from] AbuseStoreError),
    #[error(transparent)]
    Billing(#[from] BillingStoreError),
    #[error(transparent)]
    Claim(#[from] IdempotencyStoreError),
}

/// What an active team has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Active {
    /// Its projects with something in production, on a server that still calls.
    pub live_apps: usize,
    /// Its connected servers, as billing counts them (decision 0087).
    pub servers: usize,
    /// Whether its plan is on.
    pub paying: bool,
}

#[derive(Debug)]
pub struct TeamActive<'a, P, D, S, A, B, I, C: ?Sized> {
    pub projects: &'a P,
    pub deployments: &'a D,
    pub servers: &'a S,
    pub reports: &'a A,
    /// Each team's plan; `None` on a control plane that does not bill.
    pub billing: Option<&'a B>,
    pub claims: &'a I,
    pub clock: &'a C,
}

impl<P, D, S, A, B, I, C> TeamActive<'_, P, D, S, A, B, I, C>
where
    P: ProjectStore,
    D: DeploymentStore,
    S: ServerStore,
    A: AbuseStore,
    B: BillingStore,
    I: IdempotencyStore,
    C: Clock + ?Sized,
{
    /// What each active team has whose day nobody took yet, for `take`: one read of each kind for every team, however many
    /// there are. A team with no live app and no plan that is on is left out, and its day left for when it has one. That a
    /// day is taken here only spares the asking; `take` alone decides.
    pub async fn look(&self) -> Result<BTreeMap<TeamId, Active>, TeamActiveError> {
        // ast-grep-ignore: every-teams-rows-for-one -- one look for every team, to tell which were active.
        let projects = self.projects.all().await?;
        let mut all: BTreeMap<TeamId, Active> = BTreeMap::new();
        if let Some(billing) = self.billing {
            for on in billing.billings().await?.into_iter().filter(|b| b.standing.is_on()) {
                all.entry(on.team).or_default().paying = true;
            }
        }
        let servers = self.servers.fleet(Timestamp::from_millis(0)).await?;
        let now = self.clock.now();
        for project in self.live(&projects, &servers, now).await? {
            all.entry(project.team.clone()).or_default().live_apps += 1;
        }
        for server in &servers {
            if let Some(active) = all.get_mut(&server.team) {
                active.servers += 1;
            }
        }
        let days: Vec<String> = all.keys().map(|team| day_of(team, now)).collect();
        let scope = IdempotencyScope::active_days();
        let taken = self.claims.taken(scope.as_str(), &days, now.minus(KEY_KEPT_FOR)).await?;
        all.retain(|team, _| !taken.contains(&day_of(team, now)));
        Ok(all)
    }

    /// Takes the day of `team`, which `look` found active: whether nobody had before, and whoever is told so says it, at
    /// once.
    pub async fn take(&self, team: &TeamId) -> Result<bool, TeamActiveError> {
        let now = self.clock.now();
        let (scope, day) = (IdempotencyScope::active_days(), day_of(team, now));
        let taken = self.claims.take(scope.as_str(), &day, "", now, now.minus(KEY_KEPT_FOR)).await?;
        // An event carries the time it is sent: a day taken just before midnight is over by now, and the next has its own.
        let still_today = self.clock.now().date() == now.date();
        Ok(taken == Taken::Fresh && still_today)
    }

    /// Those of `projects` with something in production that is neither stopped nor taken down, where one of their own team's `servers`
    /// that still call has it: the one it is placed on, or any for one placed nowhere.
    async fn live<'p>(
        &self,
        projects: &'p [Project],
        servers: &[ServerRecord],
        now: Timestamp,
    ) -> Result<Vec<&'p Project>, TeamActiveError> {
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let placements = self.servers.placements_of(&ids).await?;
        let placed: BTreeMap<&ProjectId, &ServerId> = placements
            .iter()
            .filter(|p| p.environment == EnvTarget::Production)
            .map(|p| (&p.project, &p.server))
            .collect();
        let taken_down = self.reports.taken_down_of(&ids).await?;
        let taken_down: BTreeSet<&ProjectId> = taken_down.iter().map(|t| &t.project).collect();
        let serving = self.deployments.in_production(&ids).await?;
        let calling = || servers.iter().filter(|s| now.since(s.last_seen) <= CALLED_WITHIN);
        let on: BTreeSet<(&TeamId, &ServerId)> = calling().map(|s| (&s.team, &s.id)).collect();
        let anywhere: BTreeSet<&TeamId> = calling().map(|s| &s.team).collect();
        let runs = |project: &Project| match placed.get(&project.id) {
            Some(server) => on.contains(&(&project.team, *server)),
            None => anywhere.contains(&project.team),
        };
        let ended = |p: &Project| p.stopped.is_some() || taken_down.contains(&p.id);
        let live = |p: &&Project| serving.contains(&p.id) && !ended(p) && runs(p);
        Ok(projects.iter().filter(live).collect())
    }
}

/// The key `team`'s day at `at` is taken under.
fn day_of(team: &TeamId, at: Timestamp) -> String {
    format!("{team}/{}", at.date())
}

#[cfg(test)]
#[path = "team_active_tests.rs"]
mod tests;
