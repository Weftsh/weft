//! Why a team's apps stay where they are while its account is at the limit (decision 0254): the sentences are
//! `weft_domain::autoscale_stays`'s, and this reads what they are about, for the list of accounts and for the reason of a
//! hold in the activity log.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::autoscale_even::evening_out;
use weft_domain::autoscale_load::PassedOver;
use weft_domain::autoscale_stays::stays;
use weft_domain::{
    CloudAccount, CloudKind, CloudServer, EnvTarget, Headroom, HoldReason, Pool, PoolServer, Project,
    ProjectId, Scaling, ScalingMode, explain,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue,
    MetricStore, MoveStore, ProjectStore, Routed, Sealer, ServerStore, SpreadStore, Standing,
};

use crate::autoscale_evens::{from_a_folder, pass_over, rests};
use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::pinned::pinned_productions;
use crate::pool::{Waiting, pool_of};
use crate::pool_load::{Minutes, add_loads};
use crate::whereabouts::Whereabouts;

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + SpreadStore + EdgeStore,
    Cl: CloudStore,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Why `decision` was made in `account`, for the activity log and the mail: a hold at the limit says why no app
    /// moves to make room as well.
    pub(crate) fn why(&self, decision: &Scaling, account: &CloudAccount, pool: &Pool) -> String {
        let why = explain(decision, &self.policy, pool);
        if *decision != Scaling::Hold(HoldReason::AtMaxServers) {
            return why;
        }
        let not_on = (account.scaling != ScalingMode::On).then_some(account.kind);
        let said = stays(&self.policy, pool, not_on);
        if said.is_empty() { why } else { format!("{why}. {}", said.join(" ")) }
    }

    /// Why no app moves to an emptier server, for each of `accounts`, the team's with the servers Weft made there, that
    /// is at its limit and has something to say. Where apps are is read only if one is at its limit, and what they did
    /// never: every server is taken as quiet, as a server whose processors are at work is the activity log's to tell.
    pub async fn stays(
        &self,
        accounts: &[(CloudAccount, Vec<CloudServer>)],
    ) -> Result<BTreeMap<CloudKind, Vec<String>>, AutoscaleError> {
        let full = |(account, made): &&(CloudAccount, Vec<CloudServer>)| {
            let kept = u32::try_from(made.len()).unwrap_or(u32::MAX);
            Headroom::of(kept, account.max_servers) == Headroom::AtLimit
        };
        let at_limit: Vec<CloudKind> =
            accounts.iter().filter(full).map(|(account, _)| account.kind).collect();
        if at_limit.is_empty() {
            return Ok(BTreeMap::new());
        }
        let projects = self.projects.list(self.team).await?;
        let mut pool = self.quiet_pool(&projects).await?;
        // The account the autoscaler scales, whichever is at its limit: with none, each one that is would have to.
        let scaled = accounts.iter().map(|(account, _)| account).find(|a| a.scaling != ScalingMode::Off);
        if scaled.is_some_and(|a| a.scaling == ScalingMode::On) {
            self.ask_every_app(&mut pool).await?;
        }
        let not_on = |kind| match scaled {
            Some(account) if account.scaling == ScalingMode::On => None,
            Some(account) => Some(account.kind),
            None => Some(kind),
        };
        let said = at_limit.into_iter().map(|kind| (kind, stays(&self.policy, &pool, not_on(kind))));
        Ok(said.filter(|(_, said)| !said.is_empty()).collect())
    }

    /// The team's servers with where its apps are, read for this team alone, each server as if its apps did nothing.
    async fn quiet_pool(&self, projects: &[Project]) -> Result<Pool, AutoscaleError> {
        let now = self.clock.now();
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let records = self.servers.list(self.team).await?;
        // Before the placements, as `Moving::whereabouts` reads them: a failover makes a spread the app's home.
        let spreads = self.servers.spreads_of(&ids).await?;
        let whereabouts = Whereabouts {
            placements: self.servers.placements_of(&ids).await?,
            moving: self.servers.moving_in(self.team).await?,
            pinned: pinned_productions(self.domains, &ids, self.published).await?,
            spreads,
            // Only whether a server may be removed hangs on what it still forwards.
            lingering: Vec::new(),
        };
        let mut pool = pool_of(0, &[], &records, &whereabouts, None, Waiting::default(), now);
        let names = projects.iter().map(|p| (p.id.clone(), p.name.to_string())).collect();
        let minutes = Minutes { names, ..Minutes::default() };
        add_loads(&mut pool, &records, &whereabouts, &minutes, &self.policy, now);
        for load in pool.servers.iter_mut().map(|server| &mut server.load) {
            load.cpus = Some(1);
            load.cpu_ms.fill(Some(0));
        }
        Ok(pool)
    }

    /// Passes over in `pool` each app the rule names that may not go now, as a look does, until one may or none is left:
    /// what says so is read once, for all of the pool's apps.
    async fn ask_every_app(&self, pool: &mut Pool) -> Result<(), AutoscaleError> {
        if evening_out(&self.policy, pool).is_none() {
            return self.ask_what_a_drain_takes(pool).await;
        }
        let now = self.clock.now();
        let ids = projects_on(pool.servers.iter());
        let moves = self.servers.last_moves(&ids).await?;
        let builds = self.builds(&ids).await?;
        while let Some(Scaling::Even { project, environment, .. }) = evening_out(&self.policy, pool) {
            let last = moves.iter().find(|m| m.project == project && m.environment == environment);
            let why = last.and_then(|last| rests(last, &self.policy, now));
            let Some(why) = why.or_else(|| builds.folder(&project, environment)) else { return Ok(()) };
            pass_over(pool, &project, environment, why);
        }
        pass_over_folders(pool, &builds);
        Ok(())
    }

    /// Asks the apps the rule had no need to ask, on each server with an app that only a drain moves: one whose build is
    /// on that server alone is in the drain's way.
    pub(crate) async fn ask_what_a_drain_takes(&self, pool: &mut Pool) -> Result<(), AutoscaleError> {
        let ids = projects_on(pool.servers.iter().filter(|s| holds_a_pinned(s)));
        if ids.is_empty() {
            return Ok(());
        }
        let builds = self.builds(&ids).await?;
        pass_over_folders(pool, &builds);
        Ok(())
    }

    async fn builds(&self, ids: &[ProjectId]) -> Result<Builds, AutoscaleError> {
        let routed = self.deployments.routed(ids).await?;
        Ok(Builds { routed, standing: self.deployments.standing(ids).await? })
    }
}

/// What some projects' apps serve, read once for them all.
struct Builds {
    routed: Vec<Routed>,
    standing: Vec<Standing>,
}

impl Builds {
    fn folder(&self, project: &ProjectId, environment: EnvTarget) -> Option<PassedOver> {
        // What production serves may be older than its branch's newest, which is all `routed` has.
        let serves = self.standing.iter().find(|s| &s.project == project)?.production.clone();
        let production = serves.as_ref().map(|r| r.id.clone());
        let newest = self.routed.iter().find(|r| &r.project == project)?.ready.iter().cloned();
        let revisions: Vec<_> = newest.chain(serves).collect();
        from_a_folder(environment, production.as_ref(), &revisions)
    }
}

fn holds_a_pinned(server: &PoolServer) -> bool {
    server.load.apps.iter().any(|app| app.pinned_by.is_some())
}

/// The projects with an app on `servers`, each once.
fn projects_on<'a>(servers: impl Iterator<Item = &'a PoolServer>) -> Vec<ProjectId> {
    let all: BTreeSet<_> = servers.flat_map(|s| &s.load.apps).map(|app| app.project.clone()).collect();
    all.into_iter().collect()
}

/// Passes over each app from a folder beside one that only a drain moves, also one that rests as well: it stays when it
/// has rested, too.
fn pass_over_folders(pool: &mut Pool, builds: &Builds) {
    for server in pool.servers.iter_mut().filter(|s| holds_a_pinned(s)) {
        for app in &mut server.load.apps {
            app.passed_over = builds.folder(&app.project, app.environment).or(app.passed_over);
        }
    }
}
