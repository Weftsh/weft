//! The apps a decision of the autoscaler hangs on: those of which another server has to be able to get the build
//! (decision 0071, `BooksWhatCanGo` in `specs/tla/UnroutedMoves.tla`). Only the team's bucket can say so, and it is asked
//! for no other app. A server is added, or kept, for a busy one only where one of its apps could go there: with none that
//! can, it would stand empty, be removed again, and be added again.

use crate::autoscale::{HoldReason, Pool, PoolServer, Scaling, ScalingPolicy, short_of_memory};
use crate::autoscale_spread::busy_ones;
use crate::env::EnvTarget;
use crate::ids::ProjectId;

/// The apps that `decision`, made on `pool`, takes to be able to run on another server.
pub fn hangs_on(decision: &Scaling, policy: &ScalingPolicy, pool: &Pool) -> Vec<(ProjectId, EnvTarget)> {
    match decision {
        Scaling::Relieve { project, environment, .. } | Scaling::Even { project, environment, .. } => {
            vec![(project.clone(), *environment)]
        }
        Scaling::Spread { project, .. } => vec![(project.clone(), EnvTarget::Production)],
        Scaling::Drain(id) => could_go(pool.servers.iter().filter(|s| &s.id == id)),
        // Memory runs short whether any app can go or not, so what is done for that hangs on none.
        Scaling::ScaleOut | Scaling::Undrain(_) | Scaling::Hold(HoldReason::AtMaxServers)
            if !short_of_memory(policy, pool) =>
        {
            could_go(busy_ones(policy, pool).into_iter())
        }
        Scaling::ScaleOut
        | Scaling::Undrain(_)
        | Scaling::Hold(_)
        | Scaling::Destroy(_)
        | Scaling::EndSpread { .. } => Vec::new(),
    }
}

/// Each app of `servers` that the pool has moving or spreading, as far as it knows.
fn could_go<'a>(servers: impl Iterator<Item = &'a PoolServer>) -> Vec<(ProjectId, EnvTarget)> {
    let apps = servers.flat_map(|s| &s.load.apps).filter(|a| a.movable || a.spreads());
    apps.map(|a| (a.project.clone(), a.environment)).collect()
}
