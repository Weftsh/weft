//! Deploying: a revision per build, and the production alias moved between revisions without rebuilding.
//!
//! Alias changes are read-modify-compare-and-set, retried when another writer got there first, as
//! `specs/tla/AliasSwap.tla` models.

use std::collections::BTreeSet;

use weft_domain::{
    AliasError, BuildEnd, EnvTarget, GitHubIds, ProductionAlias, Project, ProjectId, RefError, Revision,
    RevisionId, RevisionStatus, Running, SmokeTest, StatusChangeRefused, check_branch, check_commit,
    held_message, routed_as,
};
use weft_ports::{Clock, DeploymentStore, DeploymentStoreError, Ids, Standing};

use crate::ended::{BuildNotes, Reported};

/// How many times an alias change is tried before giving up on a busy alias.
pub(crate) const ATTEMPTS: usize = 3;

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

impl DeploymentList {
    /// How many of production's deployments stand ready.
    pub fn ready_in_production(&self) -> usize {
        ready_in_production(&self.revisions)
    }
}

fn ready_in_production(made: &[Revision]) -> usize {
    made.iter().filter(|revision| production_ready(revision)).count()
}

fn production_ready(revision: &Revision) -> bool {
    revision.status == RevisionStatus::Ready && revision.environment == EnvTarget::Production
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
            stops: project.stops,
            removed: None,
            created_at: self.clock.now(),
        })
    }

    /// Records what a revision's build found it runs (decision 0080), held to what a deployment keeps. Only a ready
    /// build's: one that failed or was skipped runs nothing, and says nothing of what it would have run. `revision` is as
    /// its report left it: one that is ready stays so.
    pub async fn describe(&self, revision: &Revision, running: Running) -> Result<(), DeployError> {
        if revision.status != RevisionStatus::Ready {
            return Ok(());
        }
        Ok(self.store.set_running(&revision.project, &revision.id, running.bounded()).await?)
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
        let found = self.find(project, revision).await?;
        let said = BuildNotes { warnings, commit: built, commit_message };
        Ok(self.finish_found(found, end, said).await?.revision)
    }

    /// `finish` for a deployment just `found`, which is not read again.
    pub(crate) async fn finish_found(
        &self,
        mut found: Revision,
        end: BuildEnd,
        said: BuildNotes,
    ) -> Result<Reported, DeployError> {
        let to = end.status();
        if found.status == to {
            let ready = self.go_live_if_newest(&found).await?;
            return Ok(Reported { ready, ..found.into() });
        }
        found.status = found.status.finish(to)?;
        found.failure = end.reason().map(str::to_owned);
        found.warnings = said.warnings;
        // The commit a deploy of a branch was built from, which the server says once it has the code; never one
        // git could take for an option, and never in place of the commit the deploy named.
        let built = said.commit.filter(|commit| check_commit(commit).is_ok());
        found.commit = found.commit.take().or(built);
        // The commit's message, once the server (or a push) said it; never in place of one already kept.
        let message = said.commit_message.map(|m| held_message(&m)).filter(|m| !m.is_empty());
        found.commit_message = found.commit_message.take().or(message);
        self.store
            .set_status(
                &found.project,
                &found.id,
                found.status,
                found.failure.clone(),
                found.warnings.clone(),
                found.commit.clone(),
                found.commit_message.clone(),
            )
            .await?;
        let ready = self.go_live_if_newest(&found).await?;
        Ok(Reported { ready, ..found.into() })
    }

    /// A production build that finished ready goes live if it was deployed after the revision production
    /// serves and production was not rolled back (decision 0040). "After" is judged against the alias read
    /// in the same compare-and-set, in the order the store keeps deploys (`specs/tla/Deploys.tla`'s
    /// `must-fail-stale` judges it against an earlier read, and an older build replaces a newer one). Production's
    /// as it was deployed, whatever the project's branch is now (decision 0065); any other does nothing, nor does one
    /// that is gone, looked at with the alias or after it (`DeploymentStore::history`). Answers how many of production's
    /// deployments stood ready then; none for a deployment that is not judged.
    async fn go_live_if_newest(&self, built: &Revision) -> Result<Option<usize>, DeployError> {
        if !production_ready(built) {
            return Ok(None);
        }
        let (project, revision) = (&built.project, &built.id);
        for _ in 0..ATTEMPTS {
            // Newest first: `revision` was deployed after what production serves if it comes before that, or if the store
            // no longer has that one, which is older than anything it has.
            let (mut alias, made) = self.store.history(project).await?;
            let (read, ready) = (alias.version(), Some(ready_in_production(&made)));
            if !made.iter().any(|r| &r.id == revision && !r.gone(&alias)) {
                return Ok(ready);
            }
            let newer = made.iter().take_while(|r| !alias.ends_newer(&r.id)).any(|r| &r.id == revision);
            if !alias.promote_finished(revision, RevisionStatus::Ready, newer, read)? {
                return Ok(ready);
            }
            match self.store.save_alias(project, &alias, read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                other => return Ok(other.map(|()| ready)?),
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
            let (mut alias, made) = self.store.history(project).await?;
            let read = alias.version();
            alias.await_build(read)?;
            let older = made.into_iter().skip_while(|r| r.id != build.id).skip(1);
            let passed = older.filter(|r| r.environment == EnvTarget::Production).map(|r| r.id);
            match self.store.save_alias(project, &alias.passing_over(passed), read).await {
                Err(DeploymentStoreError::Conflict) => continue,
                Err(other) => return Err(other.into()),
                // It may have been built meanwhile, while a rollback held.
                Ok(()) => {
                    return self.go_live_if_newest(&self.find(project, &build.id).await?).await.map(drop);
                }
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
        let (alias, revisions) = self.store.history(project).await?;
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

/// What `project`'s production serves, `beside` being a deployment of its that was read. None where that does not read
/// back, which the store logs with why. A read that fails does not say whether it is that, so the store is asked once more
/// (`DeploymentStore::named`): one that does not answer fails this.
pub(crate) async fn alias_beside(
    store: &(impl DeploymentStore + ?Sized),
    project: &ProjectId,
    beside: &RevisionId,
) -> Result<Option<ProductionAlias>, DeploymentStoreError> {
    if let Ok(alias) = store.alias(project).await {
        return Ok(Some(alias));
    }
    let its = (project.clone(), beside.clone());
    let mut named = store.named(&BTreeSet::from([its.clone()])).await?;
    Ok(named.remove(&its).map(|(_, alias)| alias))
}

/// What is routed of `project`'s `app` by its `revisions` and by what its production serves, which is read here, after them
/// (`routed_as`). None where that hangs on an alias that does not read back: whoever looks at many apps passes over this one,
/// and does nothing with it on a guess. What production serves changes nothing of the previews, or where there is no build.
pub(crate) async fn routed_if_known<'r>(
    store: &(impl DeploymentStore + ?Sized),
    project: &ProjectId,
    app: EnvTarget,
    revisions: &'r [Revision],
) -> Result<Option<Vec<&'r Revision>>, DeploymentStoreError> {
    let alias = match revisions.first() {
        Some(newest) if app == EnvTarget::Production => alias_beside(store, project, &newest.id).await?,
        _ => Some(ProductionAlias::default()),
    };
    if alias.is_none() {
        say_unread(project, "what is routed of it");
    }
    Ok(alias.map(|alias| routed_as(app, alias.current(), revisions)))
}

/// Tells the operator whose row does not read back, and `what` hangs on it; the store says once what in the row does not.
/// Not for a claim, which servers ask for every few seconds.
pub(crate) fn say_unread(project: &ProjectId, what: &str) {
    tracing::warn!(%project, "{what} is not known: its row in `aliases` does not read back");
}

#[cfg(test)]
#[path = "deployments_tests.rs"]
mod tests;
