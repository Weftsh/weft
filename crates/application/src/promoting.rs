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
    Clock, DeploymentStore, DeploymentStoreError, Ids, JobQueue, MoveStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::{ATTEMPTS, DeployError, Deployments};
use crate::free_gate::PlanGate;
use crate::placing::{Placing, ids_of, memory_there};

/// How production's alias and the project's deployments, newest first, stood at one moment, or the deployments a moment
/// after the alias (`DeploymentStore::history`). Never the alias after the deployments: a removal in between has moved it
/// on already, so a write that rests on both would go through (`must-fail-read-first` of `specs/tla/PreviewRemoval.tla`).
pub type Stood<'a> = (&'a ProductionAlias, &'a [Revision]);

/// What whoever moves a project's production has read of it, so that nothing of it is read twice.
#[derive(Debug, Clone, Copy)]
pub struct ReadToMove<'a> {
    /// The projects of its team, itself among them.
    pub ours: &'a [Project],
    pub project: &'a Project,
    /// Whether production was seen placed on a server.
    pub placed: bool,
    pub stood: Stood<'a>,
}

/// Production, moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// What it serves now.
    pub revision: Revision,
    /// The alias as it was written.
    pub alias: ProductionAlias,
    /// Where production went, if it was placed nowhere before.
    pub placed: Option<Placement>,
    /// Somebody moved production between the read and the write, so what was read before no longer holds.
    pub in_between: bool,
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// Points production at `found`, made as production's (`Deployments::promotable`). It is placed first, so no routing
    /// table names it everywhere, and nothing is left to fail once production has moved.
    pub async fn promote_from(&self, read: ReadToMove<'_>, found: &Revision) -> Result<Moved, BuildError> {
        let ready = found.status == RevisionStatus::Ready;
        let placed = if ready { self.placed_first(read, found).await? } else { None };
        let moved = self.deployments().point(&read.project.id, Some(&found.id), read.stood).await?;
        Ok(Moved { placed, ..moved })
    }

    /// Points production back at the deployment it served before (`goes_back_to`), placed first as above. A project with
    /// nothing to go back to is not placed for asking.
    pub async fn rollback_from(&self, read: ReadToMove<'_>) -> Result<Moved, BuildError> {
        let target = self.deployments().goes_back_to(&read.project.id, read.stood).await?;
        let placed = self.placed_first(read, &target).await?;
        let moved = self.deployments().point(&read.project.id, None, read.stood).await?;
        Ok(Moved { placed, ..moved })
    }

    async fn placed_first(
        &self,
        read: ReadToMove<'_>,
        serves: &Revision,
    ) -> Result<Option<Placement>, BuildError> {
        if read.placed {
            return Ok(None);
        }
        self.place_production(read.ours, read.project, serves).await
    }

    /// Builds `preview`'s commit as production's, to go live once it is ready. The deployments are read again once its
    /// build is made (`await_build`): what was made since they `stood` so is passed over too. Asked again while that
    /// build is under way, it is that build, unless production was deployed or the project stopped since: an older build never
    /// goes live over a newer one (`must-fail-reuse` in `specs/tla`), nor one from before a stop, so the commit is built
    /// anew.
    pub async fn promote_preview(
        &self,
        project: &Project,
        preview: &Revision,
        (alias, made): Stood<'_>,
    ) -> Result<Revision, BuildError> {
        if preview.status != RevisionStatus::Ready {
            return Err(DeployError::from(AliasError::NotReady(preview.id.clone())).into());
        }
        let its = |r: &Revision| r.promoted_from.as_ref() == Some(&preview.id);
        if let Some(live) = made.iter().find(|r| its(r) && Some(&r.id) == alias.current()) {
            return Err(DeployError::from(AliasError::AlreadyCurrent(live.id.clone())).into());
        }
        let stands = |r: &Revision| matches!(r.status, RevisionStatus::Building | RevisionStatus::Ready);
        let newest = made.iter().find(|r| r.environment == EnvTarget::Production && stands(r));
        let goes_on =
            |r: &&Revision| its(r) && r.status == RevisionStatus::Building && r.stops == project.stops;
        let build = match newest.filter(goes_on) {
            Some(under_way) => under_way.clone(),
            None => {
                self.room_for(project).await?;
                let build = self.deployments().start_promoted(project, preview).await?;
                self.queue(project, build, false).await?.0
            }
        };
        self.deployments().await_build(&build).await?;
        Ok(build)
    }

    pub(crate) async fn place_production(
        &self,
        ours: &[Project],
        project: &Project,
        serves: &Revision,
    ) -> Result<Option<Placement>, BuildError> {
        let placing = Placing { servers: self.servers, clock: self.clock };
        Ok(placing.place_production(ours, project, serves).await?)
    }
}

impl<D: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Deployments<'_, D, I, C> {
    /// Production's own revision of `preview`, still to be built: the same commit, with production's variables and key
    /// (decision 0248). It is asked for now, so it has the stops of `project` now, whenever the preview was made.
    pub(crate) async fn start_promoted(
        &self,
        project: &Project,
        preview: &Revision,
    ) -> Result<Revision, DeployError> {
        if preview.commit.is_none() {
            return Err(DeployError::NoCommit(preview.id.clone()));
        }
        let revision = Revision {
            id: self.next_id()?,
            environment: EnvTarget::Production,
            promoted_from: Some(preview.promoted_from.clone().unwrap_or_else(|| preview.id.clone())),
            stops: project.stops,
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

    /// What a rollback of production, standing as it `stood`, goes back to: the newest it served before that it may serve
    /// again. One made as a preview, promoted before decision 0248, is passed over, and is the refusal where production
    /// served nothing else.
    pub(crate) async fn goes_back_to(
        &self,
        project: &ProjectId,
        (alias, made): Stood<'_>,
    ) -> Result<Revision, DeployError> {
        for id in alias.previous().iter().rev() {
            let before = self.among(made, project, id).await?;
            if Self::may_serve(&before).is_ok() {
                return Ok(before);
            }
        }
        let newest = alias.rollback_target().cloned();
        Err(newest.map_or_else(|| AliasError::NothingToRollBackTo.into(), DeployError::MadeAsPreview))
    }

    /// `revision` as it stood, which production may be pointed at as far as removals go: one that is gone is refused.
    pub async fn promotable(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        (alias, made): Stood<'_>,
    ) -> Result<Revision, DeployError> {
        let found = self.among(made, project, revision).await?;
        if found.gone(alias) {
            return Err(DeployError::Gone(found.id));
        }
        Ok(found)
    }

    /// `revision` of those `made`. One that is not among them is asked for by itself, after them as it may be: so one
    /// whose row does not read back is refused as that, and not as one there never was.
    pub(crate) async fn among(
        &self,
        made: &[Revision],
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Revision, DeployError> {
        match made.iter().find(|r| &r.id == revision) {
            Some(found) => Ok(found.clone()),
            None => self.find(project, revision).await,
        }
    }

    /// Points production at `revision`, and returns it, for whoever has read nothing of the project yet.
    pub async fn promote(&self, project: &ProjectId, revision: &RevisionId) -> Result<Revision, DeployError> {
        let (alias, made) = self.store.history(project).await?;
        Ok(self.point(project, Some(revision), (&alias, &made)).await?.revision)
    }

    /// Moves production back to the revision it served before, and returns it, for whoever has read nothing yet.
    pub async fn rollback(&self, project: &ProjectId) -> Result<Revision, DeployError> {
        let (alias, made) = self.store.history(project).await?;
        Ok(self.point(project, None, (&alias, &made)).await?.revision)
    }

    /// Points production at `to`, or back at what it served before (`goes_back_to`). Nothing is rebuilt. Judged by what
    /// `stood`, which the write holds to: where somebody has moved the alias on since, all of it is read again and judged
    /// anew. What it moved to was read before the move: once production has moved, nothing is left to fail.
    pub(crate) async fn point(
        &self,
        project: &ProjectId,
        to: Option<&RevisionId>,
        stood: Stood<'_>,
    ) -> Result<Moved, DeployError> {
        let mut again = None;
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                again = Some(self.store.history(project).await?);
            }
            let stood = again.as_ref().map_or(stood, |(alias, made)| (alias, made.as_slice()));
            let read = stood.0.version();
            let (alias, revision) = match to {
                Some(to) => self.promoted(project, to, stood).await?,
                None => self.rolled_back(project, stood).await?,
            };
            match self.store.save_alias(project, &alias, read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                other => other?,
            }
            return Ok(Moved { revision, alias, placed: None, in_between: attempt > 0 });
        }
        Err(DeployError::Busy)
    }

    /// The alias pointed at `revision`. The builds of production that stand ready and are newer are passed over: one
    /// whose promotion is still to be made, its report or its control plane lost on the way, does not take production
    /// from it later. So are those made of a promoted preview, still building too: what a person chose since holds.
    async fn promoted(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        stood: Stood<'_>,
    ) -> Result<(ProductionAlias, Revision), DeployError> {
        let found = self.promotable(project, revision, stood).await?;
        Self::may_serve(&found)?;
        let (mut alias, made) = (stood.0.clone(), stood.1);
        alias.promote(revision, found.status, alias.version())?;
        // The newest first. One that is not among them was made since, and is newer than all.
        let newer = made.iter().position(|r| &r.id == revision).unwrap_or(0);
        let passed = |r: &&Revision| {
            r.environment == EnvTarget::Production
                && (r.status == RevisionStatus::Ready || r.promoted_from.is_some())
        };
        let passed = made.iter().take(newer).filter(passed).map(|r| r.id.clone());
        Ok((alias.passing_over(passed), found))
    }

    /// The alias back at what production served before.
    async fn rolled_back(
        &self,
        project: &ProjectId,
        stood: Stood<'_>,
    ) -> Result<(ProductionAlias, Revision), DeployError> {
        let target = self.goes_back_to(project, stood).await?;
        let mut alias = stood.0.clone();
        alias.rollback_to(&target.id, alias.version())?;
        Ok((alias, target))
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
    /// needs on the server it goes to. Returns where production is placed then, if anywhere.
    async fn place_production(
        &self,
        ours: &[Project],
        project: &Project,
        serves: &Revision,
    ) -> Result<Option<Placement>, ServerStoreError> {
        let environment = EnvTarget::Production;
        let its = self.servers.placements_of(from_ref(&project.id)).await?;
        if let Some(there) = its.iter().find(|p| p.environment == environment) {
            return Ok(Some(there.clone()));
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
                if let Some(there) = self.servers.place(on(server.clone(), memory_mb)).await? {
                    return Ok(Some(there));
                }
                // Its room was taken, or it stopped standing active, since that look: the next best, without it.
                room.retain(|c| c.id != server);
            }
        }
        match with_previews {
            Some(with_previews) => self.servers.place_regardless(with_previews).await,
            None => Ok(None),
        }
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
