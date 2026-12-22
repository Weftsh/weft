//! Production pointed at a deployment, whatever it was made as (`specs/tla/Promotion.tla`): a promote or a rollback
//! moves the alias alone, builds nothing, and leaves production placed. A project whose first deployment in
//! production was made as a preview has never built one as production's, so nothing placed it: every server would be
//! told to serve it, and none to deliver its background jobs. It is placed as it is promoted.

use weft_domain::{Project, Revision, RevisionId, RevisionStatus};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::placing::Placing;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// Points `project`'s production at `revision`, and returns it. It is placed first, so no routing table names it
    /// everywhere, and nothing is left to fail once production has moved.
    pub async fn promote(&self, project: &Project, revision: &RevisionId) -> Result<Revision, BuildError> {
        if self.deployments().find(&project.id, revision).await?.status == RevisionStatus::Ready {
            self.place_production(project).await?;
        }
        Ok(self.deployments().promote(&project.id, revision).await?)
    }

    /// Points `project`'s production back at the deployment it served before, and returns it, placed first as above.
    /// A project that serves nothing has nothing to go back to, and is not placed for asking.
    pub async fn rollback(&self, project: &Project) -> Result<Revision, BuildError> {
        let standing = self.deployments().standing(std::slice::from_ref(&project.id)).await?;
        if standing.iter().any(|project| project.production.is_some()) {
            self.place_production(project).await?;
        }
        Ok(self.deployments().rollback(&project.id).await?)
    }

    pub(crate) async fn place_production(&self, project: &Project) -> Result<(), BuildError> {
        let placing = Placing { servers: self.servers, clock: self.clock };
        Ok(placing.place_production(&project.team, &project.id).await?)
    }
}
