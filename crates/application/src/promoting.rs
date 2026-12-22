//! Production pointed at a deployment, whatever it was made as (`specs/tla/Promotion.tla`): a promote or a rollback
//! moves the alias alone, builds nothing, and leaves production placed. A project whose first deployment in
//! production was made as a preview has never built one as production's, so nothing placed it: every server would be
//! told to serve it, and none to deliver its background jobs. It is placed as it is promoted.

use std::slice::from_ref;

use weft_domain::{
    EnvTarget, Need, Placement, Project, Revision, RevisionId, RevisionStatus, ServerCapacity, place,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, ServerStoreError, SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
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
    /// everywhere, and nothing is left to fail once production has moved. `ours` are its team's projects.
    pub async fn promote(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &RevisionId,
    ) -> Result<Revision, BuildError> {
        let found = self.deployments().find(&project.id, revision).await?;
        if found.status == RevisionStatus::Ready {
            self.place_production(ours, project, &found).await?;
        }
        Ok(self.deployments().promote(&project.id, revision).await?)
    }

    /// Points `project`'s production back at the deployment it served before, and returns it, placed first as above.
    /// A project with nothing to go back to is not placed for asking.
    pub async fn rollback(&self, ours: &[Project], project: &Project) -> Result<Revision, BuildError> {
        let alias = self.deployments.alias(&project.id).await.map_err(DeployError::from)?;
        if let Some(target) = alias.rollback_target() {
            let target = self.deployments().find(&project.id, target).await?;
            self.place_production(ours, project, &target).await?;
        }
        Ok(self.deployments().rollback(&project.id).await?)
    }

    pub(crate) async fn place_production(
        &self,
        ours: &[Project],
        project: &Project,
        serves: &Revision,
    ) -> Result<(), BuildError> {
        let placing = Placing { servers: self.servers, clock: self.clock };
        Ok(placing.place_production(ours, project, serves).await?)
    }
}

impl<S: ServerStore + MoveStore + SpreadStore + ?Sized, C: Clock + ?Sized> Placing<'_, S, C> {
    /// Places `project`'s production if it is placed nowhere, for a deployment made as a preview that production
    /// comes to serve: on the server of the previews, which has its build, if production fits there; else where a
    /// production deploy would go, whose server builds it again; and where that is nowhere, with the previews all the
    /// same, whose server runs it already. One with no commit, deployed from a folder, is built again by no other
    /// server (`Builds::rebuild`), so its production goes with the previews whatever their server takes.
    async fn place_production(
        &self,
        ours: &[Project],
        project: &Project,
        serves: &Revision,
    ) -> Result<(), ServerStoreError> {
        let environment = EnvTarget::Production;
        let its = self.servers.placements_of(from_ref(&project.id)).await?;
        if its.iter().any(|p| p.environment == environment) {
            return Ok(());
        }
        let previews = its.into_iter().next().map(|p| p.server);
        let need = Need::for_environment(environment);
        let chosen = if previews.is_some() && serves.commit.is_none() {
            previews
        } else {
            let room = self.room_beside(ours, project).await?;
            let there: Vec<_> = room.iter().filter(|c| Some(&c.id) == previews.as_ref()).cloned().collect();
            place(&need, &there).or_else(|_| place(&need, &room)).ok().or(previews)
        };
        if let Some(server) = chosen {
            let (project, placed_at) = (project.id.clone(), self.clock.now());
            let memory_mb = need.memory_mb;
            self.servers.place(Placement { project, environment, server, memory_mb, placed_at }).await?;
        }
        Ok(())
    }

    /// The room on each server of `project`'s team, beside what the apps of the team's projects, `ours`, take there: no
    /// other team's are on them (decision 0041), so none is read (decision 0162).
    async fn room_beside(
        &self,
        ours: &[Project],
        project: &Project,
    ) -> Result<Vec<ServerCapacity>, ServerStoreError> {
        let ids: Vec<_> = ours.iter().map(|project| project.id.clone()).collect();
        let spreads = self.servers.spreads_of(&ids).await?;
        let placements = self.servers.placements_of(&ids).await?;
        self.room(&project.team, &placements, &spreads).await
    }
}
