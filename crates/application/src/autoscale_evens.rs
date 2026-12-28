//! The autoscaler's moves that even a full and an almost empty server out (decision 0246, `specs/tla/Autoscaler.tla`).
//! The pool says which app would go (`weft_domain::autoscale_even`); what the pool does not hold is asked here, of that app
//! alone: whether it has rested. If not, the rule is asked again without it, in the same look. Then the move is booked
//! only while the pool is as it was when it was decided.
//!
//! Whether the team's bucket has the builds of the apps a decision hangs on is asked here in the same way, whatever was
//! decided (decision 0071): an app whose build is not there yet, or whose production does not read back, keeps no other from
//! what could be done for it.

use std::collections::BTreeSet;

use weft_domain::autoscale::hangs_on;
use weft_domain::autoscale_even::EvenSeen;
use weft_domain::autoscale_load::PassedOver;
use weft_domain::{EnvTarget, Move, MovePhase, Pool, ProjectId, Scaling, ScalingPolicy, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, Clock, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue, MetricStore,
    MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::only_builds::InBucket;

/// What says what to do about a pool: `decide`, or `spreading` for a team with no cloud.
pub(crate) type Rule = fn(&ScalingPolicy, &Pool, Option<Timestamp>, Timestamp) -> Scaling;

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
    /// What `rule` says to do about `read`, and the pool it says so of. Each app that would even servers out is asked
    /// whether it may go now, and each that the decision hangs on whether another server can get its build, once a look. One
    /// that may not is passed over in that pool, and the rule asked again, until nothing is left to ask. The cooldown is left
    /// out of that: whether an app is left to move says in it, too, whether there is a hold at the limit to tell of.
    ///
    /// That pool is this decision's alone. What the bucket answered is so for this moment, and not a thing to tell anyone
    /// of an app (`why`), so `read` stays as it was read.
    pub(crate) async fn decided(
        &self,
        rule: Rule,
        read: &Pool,
        last_action: Option<Timestamp>,
        now: Timestamp,
    ) -> Result<(Scaling, Pool), AutoscaleError> {
        let mut pool = read.clone();
        let mut asked = BTreeSet::new();
        loop {
            let decision = rule(&self.policy, &pool, None, now);
            if let Scaling::Even { project, environment, .. } = &decision
                && let Some(why) = self.passed_over(project, *environment, now).await?
            {
                pass_over(&mut pool, project, *environment, why);
                continue;
            }
            // With no bucket, or one nobody could read, the pool has no app from a folder going anywhere already, but may
            // have one whose production does not read back: a list takes that to serve nothing.
            let ask = hangs_on(&decision, &self.policy, &pool).into_iter();
            let ask: Vec<_> = ask.filter(|app| asked.insert(app.clone())).collect();
            let apps: Vec<_> = ask.iter().map(|(project, environment)| (project, *environment)).collect();
            let said = self.builds().each_elsewhere(&apps).await?;
            let stay: Vec<_> = ask.iter().zip(said).filter(|(_, said)| *said != InBucket::Held).collect();
            if stay.is_empty() {
                return Ok((rule(&self.policy, &pool, last_action, now), pool));
            }
            for ((project, environment), _) in stay {
                stays_home(&mut pool, project, *environment);
            }
        }
    }

    /// Why an app may not move for this now, if it may not.
    async fn passed_over(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        now: Timestamp,
    ) -> Result<Option<PassedOver>, AutoscaleError> {
        let last = self.servers.last_move(project, environment).await?;
        Ok(last.and_then(|last| rests(&last, &self.policy, now)))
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

/// Has `project`'s `environment` go nowhere in `pool`, as `pool_of` and `add_loads` do an app with its only build where it
/// runs. It is not said to be one (`PassedOver::Folder`): the bucket may have the build a minute from now.
fn stays_home(pool: &mut Pool, project: &ProjectId, environment: EnvTarget) {
    for server in &mut pool.servers {
        for app in &mut server.load.apps {
            if &app.project == project && app.environment == environment {
                (app.movable, app.may_spread) = (false, false);
                server.movable &= app.spread;
            }
        }
    }
}

/// An app whose newest move is `last` rests if it moved, or that move was cancelled, within the policy's rest.
pub(crate) fn rests(last: &Move, policy: &ScalingPolicy, now: Timestamp) -> Option<PassedOver> {
    let cancelled = last.phase == MovePhase::Cancelled;
    let why = if cancelled { PassedOver::Cancelled } else { PassedOver::Moved };
    (last.changed_at > now.minus(policy.rest)).then_some(why)
}
