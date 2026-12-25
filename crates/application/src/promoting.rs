//! Production pointed at another deployment. One made as production's is served as it is: a promote or a rollback moves
//! the alias alone, builds nothing, and leaves production placed (`specs/tla/Promotion.tla`). One made as a preview is
//! never served itself, since every preview holds its key: promoting it builds its commit again as production's, which
//! goes live once it is ready (decision 0248, `specs/tla/AppKeys.tla`). One promoted before that may serve production
//! still, and may have been placed by nothing.

use std::slice::from_ref;

use weft_domain::{
    AliasError, EnvTarget, MemoryFigures, Need, Placement, ProductionAlias, Project, ProjectId, Revision,
    RevisionId, RevisionStatus, ServerCapacity, ServerId, capacities, place,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, ServerStoreError, SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::{DeployError, Deployments};
use crate::free_gate::PlanGate;
use crate::placing::{Placing, ids_of, memory_there};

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
    /// everywhere, and nothing is left to fail once production has moved. `ours` are its team's projects. For a preview,
    /// it is the build of it that is returned, still to be made. One that is gone is refused before any of that.
    pub async fn promote(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &RevisionId,
    ) -> Result<Revision, BuildError> {
        let (_, found) = self.deployments().promotable(&project.id, revision).await?;
        if found.environment == EnvTarget::Preview {
            return self.promote_preview(project, &found).await;
        }
        if found.status == RevisionStatus::Ready {
            self.place_production(ours, project, &found).await?;
        }
        Ok(self.deployments().promote(&project.id, revision).await?)
    }

    /// Builds `preview`'s commit as production's, to go live once it is ready. Asked again while that build is under way,
    /// it is that build, unless production was deployed since: an older build never goes live over a newer one, so the
    /// commit is built anew (`must-fail-reuse` in `specs/tla`).
    async fn promote_preview(&self, project: &Project, preview: &Revision) -> Result<Revision, BuildError> {
        if preview.status != RevisionStatus::Ready {
            return Err(DeployError::from(AliasError::NotReady(preview.id.clone())).into());
        }
        let list = self.deployments().list(&project.id).await?;
        let its = |r: &Revision| r.promoted_from.as_ref() == Some(&preview.id);
        let serves = list.production.as_ref();
        if let Some(live) = list.revisions.iter().find(|r| its(r) && Some(&r.id) == serves) {
            return Err(DeployError::from(AliasError::AlreadyCurrent(live.id.clone())).into());
        }
        let stands = |r: &Revision| matches!(r.status, RevisionStatus::Building | RevisionStatus::Ready);
        let newest = list.revisions.into_iter().find(|r| r.environment == EnvTarget::Production && stands(r));
        let build = match newest.filter(|r| its(r) && r.status == RevisionStatus::Building) {
            Some(under_way) => under_way,
            None => {
                self.room_for(project).await?;
                let build = self.deployments().start_promoted(preview).await?;
                self.queue(project, build, false).await?.0
            }
        };
        self.deployments().await_build(&build).await?;
        Ok(build)
    }

    /// Points `project`'s production back at the deployment it served before (`goes_back_to`), and returns it, placed
    /// first as above. A project with nothing to go back to is not placed for asking.
    pub async fn rollback(&self, ours: &[Project], project: &Project) -> Result<Revision, BuildError> {
        let alias = self.deployments.alias(&project.id).await.map_err(DeployError::from)?;
        let target = self.deployments().goes_back_to(&project.id, &alias).await?;
        self.place_production(ours, project, &target).await?;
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

impl<D: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Deployments<'_, D, I, C> {
    /// Production's own revision of `preview`, still to be built: the same commit, with production's variables and key
    /// (decision 0248).
    pub(crate) async fn start_promoted(&self, preview: &Revision) -> Result<Revision, DeployError> {
        if preview.commit.is_none() {
            return Err(DeployError::NoCommit(preview.id.clone()));
        }
        let revision = Revision {
            id: self.next_id()?,
            environment: EnvTarget::Production,
            promoted_from: Some(preview.promoted_from.clone().unwrap_or_else(|| preview.id.clone())),
            removed: None,
            status: RevisionStatus::Building,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            created_at: self.clock.now(),
            ..preview.clone()
        };
        self.store.add_revision(revision.clone()).await?;
        Ok(revision)
    }

    /// What a rollback of production, standing as `alias`, goes back to: the newest it served before that it may serve
    /// again. One made as a preview, promoted before decision 0248, is passed over, and is the refusal where production
    /// served nothing else.
    pub(crate) async fn goes_back_to(
        &self,
        project: &ProjectId,
        alias: &ProductionAlias,
    ) -> Result<Revision, DeployError> {
        for id in alias.previous().iter().rev() {
            let before = self.find(project, id).await?;
            if Self::may_serve(&before).is_ok() {
                return Ok(before);
            }
        }
        let newest = alias.rollback_target().cloned();
        Err(newest.map_or_else(|| AliasError::NothingToRollBackTo.into(), DeployError::MadeAsPreview))
    }
}

impl<S: ServerStore + MoveStore + SpreadStore + ?Sized, C: Clock + ?Sized> Placing<'_, S, C> {
    /// Places `project`'s production if it is placed nowhere, for a deployment made as a preview that production
    /// comes to serve: on the server of the previews, which has its build, if production fits there; else where a
    /// production deploy would go, whose server builds it again; and where that is nowhere, with the previews all the
    /// same, whose server runs it already. One with no commit, deployed from a folder, another server only takes from
    /// the team's bucket, where there is one and it holds the build (`Builds::rebuild`), so its production goes with
    /// the previews whatever their server takes. The store checks the room again as it records the placement; it is told
    /// to pass that by only where production goes with the previews whatever room is left. What is set aside is what it
    /// needs on the server it goes to.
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
        let need = Need::by_figures(environment, &project.memory);
        let on = |server: ServerId, memory_mb: u64| Placement {
            project: project.id.clone(),
            environment,
            server,
            memory_mb,
            placed_at: self.clock.now(),
        };
        let by_room = previews.is_none() || serves.commit.is_some();
        let mut room = if by_room {
            self.room_beside(ours, project).await?
        } else {
            capacities(&self.servers.list(&project.team).await?, &[], None, self.clock.now())
        };
        // A server that is not the team's any more is not known to take figures.
        let default = || MemoryFigures::default().megabytes(environment);
        let with_previews = previews.clone().map(|server| {
            let memory_mb = memory_there(&need, &server, &room).unwrap_or_else(default);
            on(server, memory_mb)
        });
        if by_room {
            loop {
                let there: Vec<_> =
                    room.iter().filter(|c| Some(&c.id) == previews.as_ref()).cloned().collect();
                let Ok(server) = place(&need, &there).or_else(|_| place(&need, &room)) else { break };
                let Some(memory_mb) = memory_there(&need, &server, &room) else { break };
                if self.servers.place(on(server.clone(), memory_mb)).await?.is_some() {
                    return Ok(());
                }
                // Its room was taken, or it stopped standing active, since that look: the next best, without it.
                room.retain(|c| c.id != server);
            }
        }
        if let Some(with_previews) = with_previews {
            self.servers.place_regardless(with_previews).await?;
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
        let ids = ids_of(ours);
        let spreads = self.servers.spreads_of(&ids).await?;
        let placements = self.servers.placements_of(&ids).await?;
        self.room(&project.team, &placements, &spreads).await
    }
}
