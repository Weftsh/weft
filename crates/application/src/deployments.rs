//! Deploying: a revision per build, and the production alias moved between revisions without rebuilding.
//!
//! Alias changes are read-modify-compare-and-set, retried when another writer got there first, as
//! `specs/tla/AliasSwap.tla` models.

use weft_domain::{
    AliasError, BuildEnd, EnvTarget, GitHubIds, ProductionAlias, Project, ProjectId, RefError, Revision,
    RevisionId, RevisionStatus, Running, SmokeTest, StatusChangeRefused, check_branch, check_commit,
    held_message,
};
use weft_ports::{Clock, DeploymentStore, DeploymentStoreError, Ids, Standing};

/// How many times an alias change is tried before giving up on a busy alias.
const ATTEMPTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeployError {
    #[error("no deployment {0} in this project")]
    UnknownRevision(RevisionId),
    #[error("{0}")]
    Ref(#[from] RefError),
    #[error("{0}")]
    Alias(#[from] AliasError),
    #[error("{0}")]
    Status(#[from] StatusChangeRefused),
    #[error(
        "deployment {0} was made as a preview, so its app holds the previews' key and variables: `weft promote \
         <project> {0}` builds it again as production's"
    )]
    MadeAsPreview(RevisionId),
    #[error(
        "deployment {0} is a preview with no commit to build again as production's (it was deployed from a folder, \
         say): deploy the same code to the production branch instead. Production goes on serving what it served"
    )]
    NoCommit(RevisionId),
    #[error(
        "deployment {0} cannot go to production: its preview was removed, and its build may be deleted at any moment. To \
         have it back, deploy the branch again, then promote that deployment"
    )]
    Gone(RevisionId),
    #[error(
        "{0} is the project's production branch, which has no preview to remove: what it deployed is production's"
    )]
    ProductionBranch(String),
    #[error("the project never deployed the branch {0}, so it has no preview to remove")]
    NeverDeployed(String),
    #[error("{0} is not a ready preview: only those are smoke-tested")]
    NotSmokeTested(RevisionId),
    #[error("production changed {ATTEMPTS} times while this was being applied: try again")]
    Busy,
    #[error("deployments are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<DeploymentStoreError> for DeployError {
    fn from(error: DeploymentStoreError) -> Self {
        match error {
            DeploymentStoreError::UnknownRevision(id) => Self::UnknownRevision(id),
            DeploymentStoreError::Conflict => Self::Busy,
            DeploymentStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// Refuses a branch or commit no repository could hold, or that `git` on a server could read as an option.
pub(crate) fn check(branch: &str, commit: Option<&str>) -> Result<(), RefError> {
    check_branch(branch)?;
    commit.map_or(Ok(()), check_commit)
}

/// A project's revisions with the one production serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentList {
    pub revisions: Vec<Revision>,
    pub production: Option<RevisionId>,
    /// Production was rolled back, and builds that finish wait until a person promotes one.
    pub rolled_back: bool,
}

#[derive(Debug)]
pub struct Deployments<'a, S, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Deployments<'_, S, I, C> {
    /// Starts a deploy of `branch`: a new revision, building until a server reports on it.
    pub async fn start(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
    ) -> Result<Revision, DeployError> {
        self.add(self.made(project, branch, commit, self.next_id()?, None, None)?).await
    }

    /// A new revision's id.
    pub(crate) fn next_id(&self) -> Result<RevisionId, DeployError> {
        RevisionId::parse(&self.ids.next("rev")).map_err(|e| DeployError::Unavailable(e.to_string()))
    }

    /// Writes a revision just `made`.
    pub(crate) async fn add(&self, revision: Revision) -> Result<Revision, DeployError> {
        self.store.add_revision(revision.clone()).await?;
        Ok(revision)
    }

    /// The revision `id` of `branch`, not yet written: its id made beforehand (a folder's upload is marked with it
    /// first), with what GitHub said of it (decision 0142) and its commit's message when known (decision 0199).
    pub(crate) fn made(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        id: RevisionId,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<Revision, DeployError> {
        check(branch, commit.as_deref())?;
        let commit_message = commit_message.map(|m| held_message(&m)).filter(|m| !m.is_empty());
        Ok(Revision {
            id,
            project: project.id.clone(),
            branch: branch.to_owned(),
            environment: project.environment_for(branch),
            commit,
            commit_message,
            status: RevisionStatus::Building,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github,
            promoted_from: None,
            removed: None,
            created_at: self.clock.now(),
        })
    }

    /// Records what a revision's build found it runs (decision 0080), held to what a deployment keeps. Only a ready
    /// build's: one that failed or was skipped runs nothing, and says nothing of what it would have run.
    pub async fn describe(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        running: Running,
    ) -> Result<(), DeployError> {
        if self.find(project, revision).await?.status != RevisionStatus::Ready {
            return Ok(());
        }
        Ok(self.store.set_running(project, revision, running.bounded()).await?)
    }

    /// Records how a build ended. A ready build of the production branch goes live at once; a skipped one never
    /// does (decision 0068).
    ///
    /// Recording the same outcome again only finishes what the first time left undone: a control plane that stopped, or
    /// whose store failed, once the build was kept ready leaves production where it was, and the retried report moves
    /// it, never to an older build. The caller does not ask again once the job queue has been told
    /// (`JobQueue::told`): a person may have put production elsewhere since (`specs/tla/Deploys.tla`).
    pub async fn finish(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, DeployError> {
        let mut found = self.find(project, revision).await?;
        let to = end.status();
        if found.status == to {
            self.go_live_if_newest(&found).await?;
            return Ok(found);
        }
        found.status = found.status.finish(to)?;
        found.failure = end.reason().map(str::to_owned);
        found.warnings = warnings;
        // The commit a deploy of a branch was built from, which the server says once it has the code; never one
        // git could take for an option, and never in place of the commit the deploy named.
        let built = built.filter(|commit| check_commit(commit).is_ok());
        found.commit = found.commit.take().or(built);
        // The commit's message, once the server (or a push) said it; never in place of one already kept.
        let message = commit_message.map(|m| held_message(&m)).filter(|m| !m.is_empty());
        found.commit_message = found.commit_message.take().or(message);
        self.store
            .set_status(
                project,
                revision,
                found.status,
                found.failure.clone(),
                found.warnings.clone(),
                found.commit.clone(),
                found.commit_message.clone(),
            )
            .await?;
        self.go_live_if_newest(&found).await?;
        Ok(found)
    }

    /// A production build that finished ready goes live if it was deployed after the revision production
    /// serves and production was not rolled back (decision 0040). "After" is judged against the alias read
    /// in the same compare-and-set, in the order the store keeps deploys (`specs/tla/Deploys.tla`'s
    /// `must-fail-stale` judges it against an earlier read, and an older build replaces a newer one). Production's
    /// as it was deployed, whatever the project's branch is now (decision 0065); any other does nothing, nor does one
    /// that is gone, looked at after the alias as `promotable` does.
    async fn go_live_if_newest(&self, built: &Revision) -> Result<(), DeployError> {
        if built.status != RevisionStatus::Ready || built.environment != weft_domain::EnvTarget::Production {
            return Ok(());
        }
        let (project, revision) = (&built.project, &built.id);
        for _ in 0..ATTEMPTS {
            let mut alias = self.store.alias(project).await?;
            let read = alias.version();
            // Newest first: `revision` was deployed after what production serves if it comes before that, or if the store
            // no longer has that one, which is older than anything it has.
            let made = self.store.revisions(project).await?;
            if !made.iter().any(|r| &r.id == revision && !r.gone(&alias)) {
                return Ok(());
            }
            let newer = made.iter().take_while(|r| Some(&r.id) != alias.current()).any(|r| &r.id == revision);
            if !alias.promote_finished(revision, RevisionStatus::Ready, newer, read)? {
                return Ok(());
            }
            match self.store.save_alias(project, &alias, read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                other => return Ok(other?),
            }
        }
        Err(DeployError::Busy)
    }

    /// A person asked for `build`, production's of a preview: it goes live once it is ready, whatever was rolled back,
    /// and passes over every build of production made before it. Until then production serves what it does
    /// (`specs/tla/AppKeys.tla`).
    pub(crate) async fn await_build(&self, build: &Revision) -> Result<(), DeployError> {
        let project = &build.project;
        for _ in 0..ATTEMPTS {
            let mut alias = self.store.alias(project).await?;
            let read = alias.version();
            alias.await_build(read)?;
            let made = self.store.revisions(project).await?;
            let older = made.into_iter().skip_while(|r| r.id != build.id).skip(1);
            let passed = older.filter(|r| r.environment == EnvTarget::Production).map(|r| r.id);
            match self.store.save_alias(project, &alias.passing_over(passed), read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                Err(other) => return Err(other.into()),
                // It may have been built meanwhile, while a rollback held.
                Ok(()) => return self.go_live_if_newest(&self.find(project, &build.id).await?).await,
            }
        }
        Err(DeployError::Busy)
    }

    /// Whether production may be pointed at `revision`: never at one made as a preview, whose key every preview of the
    /// project holds (decision 0248).
    pub(crate) fn may_serve(revision: &Revision) -> Result<(), DeployError> {
        if revision.environment == EnvTarget::Preview {
            return Err(DeployError::MadeAsPreview(revision.id.clone()));
        }
        Ok(())
    }

    /// The project's alias as it stands and, read after it, `revision`, which production may be pointed at as far as
    /// removals go: one that is gone is refused. Never the other way around: a removal between the two reads would have
    /// moved the alias on already, and the write would go through (`must-fail-read-first` of
    /// `specs/tla/PreviewRemoval.tla`).
    pub async fn promotable(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<(ProductionAlias, Revision), DeployError> {
        let alias = self.store.alias(project).await?;
        let found = self.find(project, revision).await?;
        if found.gone(&alias) {
            return Err(DeployError::Gone(found.id));
        }
        Ok((alias, found))
    }

    /// Points production at `revision`, and returns it. Nothing is rebuilt. The builds of production that stand ready
    /// and are newer are passed over: one whose promotion is still to be made, its report or its control plane lost on
    /// the way, does not take production from it later.
    pub async fn promote(&self, project: &ProjectId, revision: &RevisionId) -> Result<Revision, DeployError> {
        for _ in 0..ATTEMPTS {
            let (mut alias, found) = self.promotable(project, revision).await?;
            Self::may_serve(&found)?;
            let read = alias.version();
            alias.promote(revision, found.status, read)?;
            let alias = alias.passing_over(self.ready_after(project, revision).await?);
            match self.store.save_alias(project, &alias, read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                other => return other.map(|()| found).map_err(Into::into),
            }
        }
        Err(DeployError::Busy)
    }

    /// The builds of production that stand ready and were deployed after `revision`, newest first, with those made of
    /// a promoted preview, still building too: what a person chose since holds.
    async fn ready_after(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Vec<RevisionId>, DeployError> {
        let newer = self.store.revisions(project).await?.into_iter().take_while(|r| &r.id != revision);
        let passed = |r: &Revision| {
            r.environment == EnvTarget::Production
                && (r.status == RevisionStatus::Ready || r.promoted_from.is_some())
        };
        Ok(newer.filter(passed).map(|r| r.id).collect())
    }

    /// Moves production back to the revision it served before (`goes_back_to`), and returns it, read before the move:
    /// once production has moved, nothing is left to fail.
    pub async fn rollback(&self, project: &ProjectId) -> Result<Revision, DeployError> {
        for _ in 0..ATTEMPTS {
            let mut alias = self.store.alias(project).await?;
            let read = alias.version();
            let target = self.goes_back_to(project, &alias).await?;
            alias.rollback_to(&target.id, read)?;
            match self.store.save_alias(project, &alias, read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                other => return other.map(|()| target).map_err(Into::into),
            }
        }
        Err(DeployError::Busy)
    }

    /// The apps `revision` runs as now (`Revision::runs_as`): where any of them is placed, it runs.
    pub async fn runs_as(&self, revision: &Revision) -> Result<Vec<EnvTarget>, DeployError> {
        let alias = self.store.alias(&revision.project).await?;
        Ok(revision.runs_as(alias.current()).collect())
    }

    /// One of a project's deployments; nothing for an id that is not one of them.
    pub async fn get(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<Revision>, DeployError> {
        Ok(self.store.revision(project, revision).await?)
    }

    pub async fn list(&self, project: &ProjectId) -> Result<DeploymentList, DeployError> {
        let revisions = self.store.revisions(project).await?;
        let alias = self.store.alias(project).await?;
        Ok(DeploymentList {
            revisions,
            production: alias.current().cloned(),
            rolled_back: alias.rolled_back(),
        })
    }

    /// Keeps how a ready preview answered its smoke test (decision 0084), replacing any it kept before, and returns
    /// the deployment as it is now. Production has its uptime checks instead.
    pub async fn record_smoke(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        test: SmokeTest,
    ) -> Result<Revision, DeployError> {
        let found = self.find(project, revision).await?;
        if found.environment != EnvTarget::Preview || found.status != RevisionStatus::Ready {
            return Err(DeployError::NotSmokeTested(revision.clone()));
        }
        let test = test.bounded();
        self.store.set_smoke(project, revision, test.clone()).await?;
        Ok(Revision { smoke: Some(test), ..found })
    }

    /// Where each of `projects` stands: its newest revision and the one production serves, in the order asked.
    pub async fn standing(&self, projects: &[ProjectId]) -> Result<Vec<Standing>, DeployError> {
        Ok(self.store.standing(projects).await?)
    }

    pub(crate) async fn find(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Revision, DeployError> {
        self.store
            .revision(project, revision)
            .await?
            .ok_or_else(|| DeployError::UnknownRevision(revision.clone()))
    }
}

#[cfg(test)]
#[path = "deployments_tests.rs"]
mod tests;
