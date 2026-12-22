//! What the autoscaler decides that the pool's store does by itself: a server drained or kept, an app moved off a busy
//! server (decision 0093), a spread made or ended (decision 0178). Each is written with its entry, both or neither
//! (`TellsOfThePool`), so what it did is always in the activity log, where it reads when it last acted.

use weft_domain::{Activity, Pool, Scaling, ServerId, Standing};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeStore, Ids, JobQueue,
    MetricStore, PoolStep, ProjectStore, Sealer, TellsOfThePool,
};

use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::moving::takes_apps_again;
use crate::moving_steps::saying;

/// Whether `decision` is one step of the pool's store: no provider is asked for anything, and no drain has apps to move.
pub(crate) fn in_the_pool(decision: &Scaling, pool: &Pool) -> bool {
    match decision {
        Scaling::Drain(id) => !runs_apps(pool, id),
        Scaling::Undrain(_)
        | Scaling::Relieve { .. }
        | Scaling::Spread { .. }
        | Scaling::EndSpread { .. } => true,
        Scaling::Hold(_) | Scaling::ScaleOut | Scaling::Destroy(_) => false,
    }
}

fn runs_apps(pool: &Pool, server: &ServerId) -> bool {
    pool.servers.iter().any(|s| &s.id == server && s.apps > 0)
}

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
    /// Does what `decision`, one that is `in_the_pool`, says, for `why`: the entry it was written with, or `None` when
    /// the store refused it because the pool changed since it was read.
    pub(crate) async fn step(
        &self,
        decision: &Scaling,
        pool: &Pool,
        why: String,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let moving = self.moving();
        let (step, what) = match decision {
            Scaling::Drain(server) => {
                let (from, to) = (Standing::Active, Standing::Draining);
                let drain = PoolStep::Stand { server, from, to, keep_one_active: true };
                (drain, format!("draining {server}, which runs no apps, to remove it"))
            }
            Scaling::Undrain(id) => (takes_apps_again(id), format!("kept {id}, which was being removed")),
            Scaling::Relieve { from, to, project, environment } => {
                let app = (project, *environment);
                return Ok(moving.relieve((from, to), app, AUTOSCALER, &why).await?);
            }
            Scaling::Spread { from, to, project } => {
                return self.spread(pool, (from, to), project, why).await;
            }
            Scaling::EndSpread { project, server } => {
                return self.end_spread(pool, project, server, why).await;
            }
            Scaling::Hold(_) | Scaling::ScaleOut | Scaling::Destroy(_) => return Ok(None),
        };
        let taken = moving.take(step, AUTOSCALER, saying(what, why)).await?;
        Ok(taken.map(|(_, entry)| entry))
    }
}
