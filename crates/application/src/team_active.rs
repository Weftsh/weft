//! Which teams still run an app on Weft, each said once a UTC day (decision 0028, `specs/tla/TeamActive.tla`). Every
//! control plane looks, with no lock between them: a team's day is taken in the store in one step before anything is
//! sent, so whoever took it sends, and nobody else that day.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::{EnvTarget, IdempotencyScope, KEY_KEPT_FOR, ServerId, Standing, TeamId};
use weft_ports::{
    AbuseStore, AbuseStoreError, BillingStore, BillingStoreError, Clock, DeploymentStore,
    DeploymentStoreError, IdempotencyStore, IdempotencyStoreError, ProjectStore, ProjectStoreError,
    ServerStore, ServerStoreError, Taken,
};

/// A server that has not called for this long runs nothing any more: one switched off keeps its apps' production.
const CALLED_WITHIN: Duration = Duration::from_secs(24 * 3600);

/// Why nothing is known of a team, or of any: it is looked at again the next time.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Every team that may be active: those with a project or something kept of a plan.
    pub async fn teams(&self) -> Result<BTreeSet<TeamId>, TeamActiveError> {
        let mut teams: BTreeSet<TeamId> = self.projects.all().await?.into_iter().map(|p| p.team).collect();
        if let Some(billing) = self.billing {
            teams.extend(billing.billings().await?.into_iter().map(|b| b.team));
        }
        Ok(teams)
    }

    /// What `team` has, when it is active and nobody took its day before: whoever is given it says so, at once. `None`
    /// for a team with no live app and no plan that is on, whose day is left for when it has one.
    pub async fn claim(&self, team: &TeamId) -> Result<Option<Active>, TeamActiveError> {
        let active = self.look(team).await?;
        if active.live_apps == 0 && !active.paying {
            return Ok(None);
        }
        let now = self.clock.now();
        let (scope, key) = (IdempotencyScope::active_days(), format!("{team}/{}", now.date()));
        let taken = self.claims.take(scope.as_str(), &key, "", now, now.minus(KEY_KEPT_FOR)).await?;
        // An event carries the time it is sent: a day taken just before midnight is over by now, and the next has its own.
        let still_today = self.clock.now().date() == now.date();
        Ok((taken == Taken::Fresh && still_today).then_some(active))
    }

    async fn look(&self, team: &TeamId) -> Result<Active, TeamActiveError> {
        let paying = match self.billing {
            Some(billing) => billing.billing(team).await?.is_some_and(|b| b.standing.is_on()),
            None => false,
        };
        let mut servers = self.servers.list(team).await?;
        servers.retain(|server| server.standing != Standing::Retired);
        let now = self.clock.now();
        let calling: BTreeSet<&ServerId> =
            servers.iter().filter(|s| now.since(s.last_seen) <= CALLED_WITHIN).map(|s| &s.id).collect();
        let live_apps = self.live_apps(team, &calling).await?;
        Ok(Active { live_apps, servers: servers.len(), paying })
    }

    /// The team's projects with something in production that is not taken down, where one of the servers `calling` has
    /// it: the one it is placed on, or any for one placed nowhere.
    async fn live_apps(
        &self,
        team: &TeamId,
        calling: &BTreeSet<&ServerId>,
    ) -> Result<usize, TeamActiveError> {
        let projects: Vec<_> = self.projects.list(team).await?.into_iter().map(|p| p.id).collect();
        let placements = self.servers.placements_of(&projects).await?;
        let taken_down = self.reports.taken_down_of(&projects).await?;
        let mut live = 0;
        for project in &projects {
            let placed =
                placements.iter().find(|p| p.project == *project && p.environment == EnvTarget::Production);
            let runs = placed.map_or(!calling.is_empty(), |p| calling.contains(&p.server));
            if runs
                && !taken_down.iter().any(|t| t.project == *project)
                && self.deployments.alias(project).await?.current().is_some()
            {
                live += 1;
            }
        }
        Ok(live)
    }
}

#[cfg(test)]
#[path = "team_active_tests.rs"]
mod tests;
