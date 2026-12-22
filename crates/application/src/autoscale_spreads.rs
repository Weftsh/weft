//! The autoscaler's spreads (decision 0178): a busy server's production spread to another of the team's servers, and
//! a production's newest spread ended once its servers are quiet, each by one compare-and-set in the store
//! (`SpreadStore`), which judges it again as it holds things then. A team with no cloud connected gets these and
//! nothing else: its servers are its own, so nothing is added, moved or removed for it.

use weft_domain::failover::cutoff;
use weft_domain::{
    Activity, EnvTarget, Pool, ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, Standing, explain,
    spreading,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue,
    MetricStore, PoolStep, ProjectStore, Sealer, Stepped, TellsOfThePool,
};

use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::moving_steps::saying;
use crate::pool::{Waiting, pool_of};
use crate::pool_load::{Minutes, add_loads};

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: TellsOfThePool<A> + EdgeStore,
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
    /// One look at the pool of a team with no cloud connected: a spread made or ended, in the activity log, or
    /// nothing. A team with fewer than two servers, or none whose agent takes spreads and no spread, is not read
    /// further.
    pub(crate) async fn tick_spreading(&self) -> Result<Option<Activity>, AutoscaleError> {
        let records = self.servers.list(self.team).await?;
        if records.iter().filter(|r| r.standing != Standing::Retired).count() < 2 {
            return Ok(None);
        }
        if !records.iter().any(|r| r.takes_spreads) {
            let spreads = self.servers.spreads().await?;
            if !spreads.iter().any(|s| &s.team == self.team) {
                return Ok(None);
            }
        }
        let now = self.clock.now();
        let projects = self.projects.list(self.team).await?;
        let whereabouts = self.moving().whereabouts().await?;
        let mut pool = pool_of(0, &[], &records, &whereabouts, None, Waiting::default(), now);
        let minutes =
            Minutes::read((self.metrics, self.deployments), &self.policy, &projects, &whereabouts, now)
                .await?;
        add_loads(&mut pool, &records, &whereabouts, &minutes, &self.policy, now);
        let recent = self.activity.recent_by(self.team, AUTOSCALER, 50).await?;
        let last_action = recent.iter().find(|e| e.by == AUTOSCALER && e.done).map(|e| e.at);
        let decision = spreading(&self.policy, &pool, last_action, now);
        let why = explain(&decision, &self.policy, &pool);
        self.step(&decision, &pool, why).await
    }

    /// Spreads `project`'s production from busy `from` to `to`, for `why`: a spread starting there, with the room the
    /// app takes. Its entry, if the store took it.
    pub(crate) async fn spread(
        &self,
        pool: &Pool,
        (from, to): (&ServerId, &ServerId),
        project: &ProjectId,
        why: String,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let busy = pool.servers.iter().find(|s| &s.id == from);
        let Some(app) = busy.and_then(|s| s.load.apps.iter().find(|a| &a.project == project && a.spreads()))
        else {
            return Ok(None);
        };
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
        let says = saying(format!("spreading {} from {from} to {to}", app.name), why);
        let step = PoolStep::Spread { spread: &spread, cutoff: cutoff(now) };
        Ok(self.moving().take(step, AUTOSCALER, says).await?.map(|(_, entry)| entry))
    }

    /// Ends `project`'s spread on `server`, for `why`: at once while it starts, by leaving once it serves. Its entry, if
    /// the store took it.
    pub(crate) async fn end_spread(
        &self,
        pool: &Pool,
        project: &ProjectId,
        server: &ServerId,
        why: String,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let mut lines = pool.servers.iter().flat_map(|s| &s.load.apps);
        let app = lines.find(|a| &a.project == project && a.environment == EnvTarget::Production);
        let name = app.map_or_else(|| format!("{project}'s production"), |a| a.name.clone());
        let says = |stepped: &Stepped| match stepped.still_spread {
            true => (format!("{name} leaves {server}"), why.clone()),
            false => (format!("stopped spreading {name} to {server}"), why.clone()),
        };
        let step = PoolStep::AdvanceSpread { project, server, event: SpreadEvent::End };
        Ok(self.moving().take(step, AUTOSCALER, says).await?.map(|(_, entry)| entry))
    }
}
