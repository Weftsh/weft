//! The autoscaler's spreads (decision 0178): a busy server's production spread to another of the team's servers, and
//! a production's newest spread ended once its servers are quiet, each by one compare-and-set in the store
//! (`SpreadStore`), which judges it again as it holds things then. A team with no cloud connected gets these and
//! nothing else: its servers are its own, so nothing is added, moved or removed for it.

use std::future::Future;
use std::ops::ControlFlow;

use weft_domain::failover::cutoff;
use weft_domain::{
    Activity, EnvTarget, Pool, ProjectId, Scaling, ServerId, Spread, SpreadEvent, SpreadPhase, Standing,
    explain, spreading,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue, MetricStore,
    MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
};

use crate::autoscale_reads::{PoolRows, is_old};
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::only_builds::InBucket;
use crate::pool::{Waiting, pool_of};

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + SpreadStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A>,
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
    /// One look, by `rows`, at the pool of a team with no cloud connected: a spread made or ended, in the activity log, or
    /// nothing. Rows that grew old in the wait for its turn to act are read `again`, once, and what of the team's bucket
    /// those left `unread` is said.
    pub(crate) async fn tick_spreading<F>(
        &self,
        mut rows: PoolRows,
        again: impl Fn() -> F,
        unread: &mut Option<String>,
    ) -> Result<Option<Activity>, AutoscaleError>
    where
        F: Future<Output = Result<PoolRows, AutoscaleError>>,
    {
        for has_its_turn in [false, true] {
            rows = rows.fresh(self.clock, &again).await?;
            *unread = rows.bucket_unread(self.team);
            // A person connected a cloud in the meantime: the next look goes by it.
            if !rows.accounts.is_empty() {
                break;
            }
            let by = (rows.clone(), has_its_turn);
            if let ControlFlow::Break(entry) = self.going_by(&rows).spread_by(by).await? {
                return Ok(entry);
            }
        }
        Ok(None)
    }

    /// `tick_spreading`, by these rows. It goes on, with nothing done, where they are old once its turn to act has come,
    /// unless it `has_its_turn` since before they were read. A team with fewer than two servers, or none whose agent takes spreads and no spread, is not read
    /// further.
    async fn spread_by(
        &self,
        (mut rows, has_its_turn): (PoolRows, bool),
    ) -> Result<ControlFlow<Option<Activity>>, AutoscaleError> {
        let records = &rows.records;
        if records.iter().filter(|r| r.standing != Standing::Retired).count() < 2 {
            return Ok(ControlFlow::Break(None));
        }
        if !records.iter().any(|r| r.takes_spreads) {
            let none = match &rows.apps {
                Some(apps) => apps.spreads.is_empty(),
                None => self.servers.spreads_in(self.team).await?.is_empty(),
            };
            if none {
                return Ok(ControlFlow::Break(None));
            }
        }
        let (now, read_at) = (self.clock.now(), rows.read_at);
        let (projects, whereabouts) = self.located(rows.apps.take()).await?;
        let stores = (self.metrics, self.deployments);
        let did = rows.did(stores, &self.policy, &projects, &whereabouts.placements, now).await?;
        let PoolRows { records, recent, .. } = rows;
        let mut pool = pool_of(0, &[], &records, &whereabouts, None, Waiting::default(), now);
        did.weigh(&mut pool, &records, &whereabouts, &projects, &self.policy);
        let last_action = recent.iter().find(|e| e.by == AUTOSCALER && e.done).map(|e| e.at);
        let (decision, pool) = self.decided(spreading, &pool, last_action, now).await?;
        if !matches!(decision, Scaling::Hold(_)) && !has_its_turn {
            self.turns.comes().await;
            if is_old(read_at, self.clock.now()) {
                return Ok(ControlFlow::Continue(()));
            }
        }
        let Some((what, done)) = self.spread_act(&decision, &pool).await? else {
            return Ok(ControlFlow::Break(None));
        };
        let why = explain(&decision, &self.policy, &pool);
        self.write(&recent, (what, why, done), false).await.map(ControlFlow::Break)
    }

    /// Does what a spread or a spread's end says: what it did, in the activity log's words, or `None` when the store
    /// refused it because the pool changed since it was read, or the decision is neither.
    pub(crate) async fn spread_act(
        &self,
        decision: &Scaling,
        pool: &Pool,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        match decision {
            Scaling::Spread { from, to, project } => self.spread(pool, from, to, project).await,
            Scaling::EndSpread { project, server } => self.end_spread(pool, project, server).await,
            _ => Ok(None),
        }
    }

    /// Spreads `project`'s production from busy `from` to `to`: a spread starting there, with the room the app takes. None
    /// is made of one deployed from a folder whose build the bucket does not hold: `to` could not get it.
    async fn spread(
        &self,
        pool: &Pool,
        from: &ServerId,
        to: &ServerId,
        project: &ProjectId,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        let busy = pool.servers.iter().find(|s| &s.id == from);
        // ast-grep-ignore: every-teams-rows-for-one -- what one app's load says of itself: no store is read.
        let Some(app) = busy.and_then(|s| s.load.apps.iter().find(|a| &a.project == project && a.spreads()))
        else {
            return Ok(None);
        };
        if self.builds().elsewhere(project, EnvTarget::Production).await? != InBucket::Held {
            return Ok(None);
        }
        let now = self.clock.now();
        let spread = Spread {
            team: self.team.clone(),
            project: project.clone(),
            server: to.clone(),
            memory_mb: app.memory_mb,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        let made = self.servers.spread(spread, cutoff(now)).await?;
        Ok(made.then(|| (format!("spreading {} from {from} to {to}", app.name), true)))
    }

    /// Ends `project`'s spread on `server`: at once while it starts, by leaving once it serves.
    async fn end_spread(
        &self,
        pool: &Pool,
        project: &ProjectId,
        server: &ServerId,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        if !self.servers.advance_spread(project, server, SpreadEvent::End).await? {
            return Ok(None);
        }
        let mut lines = pool.servers.iter().flat_map(|s| &s.load.apps);
        let app = lines.find(|a| &a.project == project && a.environment == EnvTarget::Production);
        let name = app.map_or_else(|| format!("{project}'s production"), |a| a.name.clone());
        let left = self.servers.spreads_of(std::slice::from_ref(project)).await?;
        let leaving = left.iter().any(|s| &s.server == server && s.phase == SpreadPhase::Leaving);
        let what = if leaving {
            format!("{name} leaves {server}")
        } else {
            format!("stopped spreading {name} to {server}")
        };
        Ok(Some((what, true)))
    }
}
