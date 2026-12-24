//! The autoscaler's moves that even a full and an almost empty server out (decision 0246, `specs/tla/Autoscaler.tla`).
//! The pool says which app would go (`weft_domain::autoscale_even`); what the pool does not hold is asked here, of that app
//! alone: whether it has rested, and whether any server can build it again. If not, the rule is asked again without
//! it, in the same look. Then the move is booked only while the pool is as it was when it was decided.

use weft_domain::autoscale::decide;
use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{EnvTarget, Pool, ProjectId, Scaling, Timestamp, routed_as};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue,
    MetricStore, MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};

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
    /// What to do about `pool`. Each app that would even servers out is asked whether it may go now, and passed over in
    /// `pool` if not, until one may or none is left. The cooldown is left out of that: whether an app is left to move
    /// says in it, too, whether there is a hold at the limit to tell of.
    pub(crate) async fn decided(
        &self,
        pool: &mut Pool,
        last_action: Option<Timestamp>,
        now: Timestamp,
    ) -> Result<Scaling, AutoscaleError> {
        while let Scaling::Even { project, environment, .. } = decide(&self.policy, pool, None, now) {
            if self.may_go(&project, environment, now).await? {
                break;
            }
            let apps = pool.servers.iter_mut().flat_map(|s| &mut s.load.apps);
            for app in apps.filter(|a| a.project == project && a.environment == environment) {
                app.passed_over = true;
            }
        }
        Ok(decide(&self.policy, pool, last_action, now))
    }

    /// Whether an app may move for this now. Not if it moved, or a move of it was cancelled, within the policy's rest;
    /// nor if a deployment routed as it came from a folder: another server has that build only from the team's bucket
    /// (decision 0096), and nothing here says that the bucket holds it and that server's agent takes it.
    async fn may_go(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        now: Timestamp,
    ) -> Result<bool, AutoscaleError> {
        let last = self.servers.last_move(project, environment).await?;
        if last.is_some_and(|m| m.changed_at > now.minus(self.policy.rest)) {
            return Ok(false);
        }
        let alias = self.deployments.alias(project).await?;
        let revisions = self.deployments.revisions(project).await?;
        Ok(routed_as(environment, alias.current(), &revisions).iter().all(|r| r.commit.is_some()))
    }

    /// Books the move `decision` says, decided on `pool`: what it did, or `None` when the store refused it because the
    /// pool changed since it was read. The next look decides again.
    pub(crate) async fn even(
        &self,
        decision: &Scaling,
        pool: &Pool,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        let Scaling::Even { from, to, project, environment } = decision else { return Ok(None) };
        let moving = self.moving();
        let seen = EvenSeen::of(&self.policy, pool, self.clock.now());
        if moving.even(from, to, (project, *environment), &seen, &self.builds()).await?.is_none() {
            return Ok(None);
        }
        let app = moving.app(project, *environment).await?;
        Ok(Some((format!("moving {app} from {from} to {to}"), true)))
    }
}
