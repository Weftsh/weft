//! The autoscaler's moves that even a full and an almost empty server out (decision 0246, `specs/tla/Autoscaler.tla`).
//! The pool says which app would go (`weft_domain::autoscale_even`); what the pool does not hold is asked here, of that app
//! alone: whether it has rested, and whether any server can build it again. If not, the rule is asked again without
//! it, in the same look. Then the move is booked only while the pool is as it was when it was decided.

use weft_domain::autoscale::decide;
use weft_domain::autoscale_even::EvenSeen;
use weft_domain::autoscale_load::PassedOver;
use weft_domain::{
    EnvTarget, HoldReason, Move, MovePhase, Pool, ProjectId, Revision, RevisionId, Scaling, ScalingPolicy,
    Timestamp, routed_as,
};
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
            let Some(why) = self.passed_over(&project, environment, now).await? else { break };
            pass_over(pool, &project, environment, why);
        }
        let decision = decide(&self.policy, pool, last_action, now);
        if decision == Scaling::Hold(HoldReason::AtMaxServers) {
            self.ask_what_a_drain_takes(pool).await?;
        }
        Ok(decision)
    }

    /// Why an app may not move for this now, if it may not.
    async fn passed_over(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        now: Timestamp,
    ) -> Result<Option<PassedOver>, AutoscaleError> {
        let last = self.servers.last_move(project, environment).await?;
        if let Some(rests) = last.and_then(|last| rests(&last, &self.policy, now)) {
            return Ok(Some(rests));
        }
        let alias = self.deployments.alias(project).await?;
        let revisions = self.deployments.revisions(project).await?;
        Ok(from_a_folder(environment, alias.current(), &revisions))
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

/// Marks `project`'s `environment` in `pool` as asked, and why it may not go.
pub(crate) fn pass_over(pool: &mut Pool, project: &ProjectId, environment: EnvTarget, why: PassedOver) {
    let apps = pool.servers.iter_mut().flat_map(|s| &mut s.load.apps);
    for app in apps.filter(|a| &a.project == project && a.environment == environment) {
        app.passed_over = Some(why);
    }
}

/// An app whose newest move is `last` rests if it moved, or that move was cancelled, within the policy's rest.
pub(crate) fn rests(last: &Move, policy: &ScalingPolicy, now: Timestamp) -> Option<PassedOver> {
    let cancelled = last.phase == MovePhase::Cancelled;
    let why = if cancelled { PassedOver::Cancelled } else { PassedOver::Moved };
    (last.changed_at > now.minus(policy.rest)).then_some(why)
}

/// An app stays if a deployment routed as it came from a folder: another server has that build only from the team's
/// bucket (decision 0096), and nothing here says that the bucket holds it and that server's agent takes it.
pub(crate) fn from_a_folder(
    environment: EnvTarget,
    production: Option<&RevisionId>,
    revisions: &[Revision],
) -> Option<PassedOver> {
    let routed = routed_as(environment, production, revisions);
    routed.iter().any(|r| r.commit.is_none()).then_some(PassedOver::Folder)
}
