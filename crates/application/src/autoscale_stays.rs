//! Why a team's apps stay where they are while its account is at the limit (decision 0254): the sentences are
//! `weft_domain::stays`'s, and this reads what they are about, for the list of accounts and for the reason of a
//! hold in the activity log.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::autoscale_even::evening_out;
use weft_domain::autoscale_load::PassedOver;
use weft_domain::{
    CloudAccount, CloudKind, CloudServer, Headroom, HoldReason, Pool, PoolServer, Project, ProjectId,
    Scaling, ScalingMode, explain, stays,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue, MetricStore,
    MoveStore, ProjectStore, Sealer, ServerStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
    TellsOfSpreads,
};

use crate::autoscale_evens::{pass_over, rests};
use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::only_builds::only_builds;
use crate::pinned::pinned_productions;
use crate::pool::{Waiting, pool_of};
use crate::pool_grown::short_where_they_run;
use crate::pool_load::{Minutes, add_loads};
use crate::whereabouts::Whereabouts;

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A>,
    Cl: TellsOfClouds<A>,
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
    /// moves to make room as well. It was made on `on`; why apps stay is told of `read`, the pool as it was read, asked
    /// what the list of accounts asks. So it says nothing of an app whose build the bucket may yet get, as the list does.
    pub(crate) async fn why(
        &self,
        decision: &Scaling,
        account: &CloudAccount,
        on: &Pool,
        mut read: Pool,
    ) -> Result<String, AutoscaleError> {
        let why = explain(decision, &self.policy, on);
        if *decision != Scaling::Hold(HoldReason::AtMaxServers) {
            return Ok(why);
        }
        let why = format!("{why}; {}", account.at_limit());
        let not_on = (account.scaling != ScalingMode::On).then_some(account.kind);
        if not_on.is_none() {
            // Whether there is a bucket could not be read: that one server alone has a build would be a guess.
            let mut apps = read.servers.iter().flat_map(|s| &s.load.apps);
            if self.bucket.is_none() && apps.any(|app| app.passed_over == Some(PassedOver::Folder)) {
                return Ok(why);
            }
            self.ask_every_app(&mut read).await?;
        }
        let said = stays(&self.policy, &read, not_on);
        Ok(if said.is_empty() { why } else { format!("{why}. {}", said.join(" ")) })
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
        // The account the autoscaler scales, whichever is at its limit: with none, each one that is would have to.
        let scaled = accounts.iter().map(|(account, _)| account).find(|a| a.scaling != ScalingMode::Off);
        let on = scaled.is_some_and(|a| a.scaling == ScalingMode::On);
        let mut pool = self.quiet_pool(&projects, on).await?;
        if on {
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

    /// The team's servers with where its apps are, read for this team alone, each server as if its apps did nothing; with
    /// `builds`, also which of them no other server can get the build of, and which have a deploy that waits for memory.
    async fn quiet_pool(&self, projects: &[Project], builds: bool) -> Result<Pool, AutoscaleError> {
        let now = self.clock.now();
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let records = self.servers.list(self.team).await?;
        // Before the placements, as `Moving::whereabouts` reads them: a failover makes a spread the app's home.
        let spreads = self.servers.spreads_of(&ids).await?;
        let placements = self.servers.placements_of(&ids).await?;
        let asked = if builds { projects } else { &[] };
        let whereabouts = Whereabouts {
            only_builds: only_builds(self.deployments, self.bucket, asked, &placements).await?,
            placements,
            moving: self.servers.moving_in(self.team).await?,
            pinned: pinned_productions(self.domains, &ids, self.published).await?,
            spreads,
            // Only whether a server may be removed hangs on what it still forwards.
            lingering: Vec::new(),
        };
        // Asked of those alone that would have too little memory for a deploy, which most teams have none of.
        let short = short_where_they_run(asked, &records, &whereabouts, now);
        let short: Vec<ProjectId> = short.into_iter().map(|(project, _)| project).collect();
        let jobs = if short.is_empty() { Vec::new() } else { self.jobs.waiting(&short, now).await? };
        let waiting = Waiting { jobs: &jobs, projects, ..Waiting::default() };
        let mut pool = pool_of(0, &[], &records, &whereabouts, None, waiting, now);
        let names = projects.iter().map(|p| (p.id.clone(), p.name.to_string())).collect();
        let minutes = Minutes { names, ..Minutes::default() };
        add_loads(&mut pool, &records, &whereabouts, &minutes, &self.policy, now);
        for load in pool.servers.iter_mut().map(|server| &mut server.load) {
            load.cpus = Some(1);
            load.cpu_ms.fill(Some(0));
        }
        Ok(pool)
    }

    /// Passes over in `pool` each app the rule names that rests, as a look does, until one may go or none is left: what says
    /// so is read once, for all of the pool's apps.
    async fn ask_every_app(&self, pool: &mut Pool) -> Result<(), AutoscaleError> {
        if evening_out(&self.policy, pool).is_none() {
            return Ok(());
        }
        let now = self.clock.now();
        let ids = projects_on(pool.servers.iter());
        let moves = self.servers.last_moves(&ids).await?;
        while let Some(Scaling::Even { project, environment, .. }) = evening_out(&self.policy, pool) {
            let last = moves.iter().find(|m| m.project == project && m.environment == environment);
            let Some(why) = last.and_then(|last| rests(last, &self.policy, now)) else { return Ok(()) };
            pass_over(pool, &project, environment, why);
        }
        Ok(())
    }
}

/// The projects with an app on `servers`, each once.
fn projects_on<'a>(servers: impl Iterator<Item = &'a PoolServer>) -> Vec<ProjectId> {
    let all: BTreeSet<_> = servers.flat_map(|s| &s.load.apps).map(|app| app.project.clone()).collect();
    all.into_iter().collect()
}
