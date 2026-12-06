//! Builds on customers' servers: a deploy becomes a revision and a build job; agents claim, renew and report
//! on jobs under leases (`specs/tla/JobLease.tla`); a report moves the revision to ready, failed or skipped. A server
//! is handed only builds of apps placed on it (`placing`, `specs/tla/Placement.tla`), since an app runs where
//! it is built.

use std::time::Duration;

use weft_domain::{
    BuildEnd, EnvTarget, Job, JobId, JobKind, JobState, Lease, LeaseError, NoPlacement, Project, Revision,
    RevisionId, RevisionStatus, ServerId, TeamId,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, ServerStoreError,
};

use crate::deployments::{DeployError, Deployments, check};
use crate::placing::{Placing, app_of};

/// How builds are leased: how long a lease lasts, how often a build is tried, how long it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildPolicy {
    pub lease: Duration,
    pub max_attempts: u32,
    /// Renewals per attempt, so a build may run for about `lease × max_renewals`.
    pub max_renewals: u32,
}

impl Default for BuildPolicy {
    fn default() -> Self {
        Self { lease: Duration::from_secs(30), max_attempts: 3, max_renewals: 60 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("{0}")]
    Queue(#[from] JobQueueError),
    #[error("{0}")]
    Deploy(#[from] DeployError),
    #[error("{0}")]
    Servers(#[from] ServerStoreError),
}

/// What a deploy would do (`--dry-run`): nothing queued, nothing placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployPlan {
    pub environment: EnvTarget,
    /// What production serves now, which a ready build of the production branch replaces.
    pub replaces: Option<RevisionId>,
    /// The server that would build and serve it, or why it would wait for one.
    pub server: Result<ServerId, NoPlacement>,
}

#[derive(Debug)]
pub struct Builds<'a, Q, D, S, I: ?Sized, C: ?Sized> {
    pub jobs: &'a Q,
    pub deployments: &'a D,
    pub servers: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: BuildPolicy,
}

impl<Q: JobQueue, D: DeploymentStore, S: ServerStore + MoveStore, I: Ids + ?Sized, C: Clock + ?Sized>
    Builds<'_, Q, D, S, I, C>
{
    fn deployments(&self) -> Deployments<'_, D, I, C> {
        Deployments { store: self.deployments, ids: self.ids, clock: self.clock }
    }

    /// A deploy someone asked for: a building revision, and the job that builds it on a server, whatever the
    /// project's own rules say of pushes (decision 0068).
    pub async fn deploy(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        self.start(project, branch, commit, false).await
    }

    /// A deploy, `pushed` when a push started it, which the project's own rules may skip.
    async fn start(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        pushed: bool,
    ) -> Result<(Revision, Job), BuildError> {
        let revision = self.deployments().start(project, branch, commit.clone()).await?;
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: revision.id.clone(),
            repo: project.repo.clone(),
            branch: branch.to_owned(),
            environment: revision.environment,
            commit,
            root: project.root.clone(),
            pushed,
            again: None,
            ahead: false,
        };
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        let job = self.jobs.enqueue(Job { id, kind, lease, created_at: self.clock.now() }).await?;
        Ok((revision, job))
    }

    /// What `deploy` would do, refused for whatever `deploy` would be refused for.
    pub async fn plan(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<&str>,
    ) -> Result<DeployPlan, BuildError> {
        check(branch, commit).map_err(DeployError::from)?;
        let environment = project.environment_for(branch);
        let replaces = match environment {
            EnvTarget::Production => self.deployments().list(&project.id).await?.production,
            EnvTarget::Preview => None,
        };
        let placing = Placing { servers: self.servers, clock: self.clock };
        let server = placing.server_for(&project.team, &project.id, environment).await?;
        Ok(DeployPlan { environment, replaces, server })
    }

    /// A deploy of a pushed commit, unless the branch's newest deployment is that commit already and did not
    /// fail: GitHub may deliver one push more than once, and a redelivery must not build it twice, nor deploy one
    /// the project's rules skipped.
    pub async fn deploy_push(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
    ) -> Result<Option<(Revision, Job)>, BuildError> {
        let list = self.deployments().list(&project.id).await?;
        let newest = list.revisions.iter().find(|r| r.branch == branch);
        if newest.is_some_and(|r| r.commit.as_deref() == Some(commit) && r.status != RevisionStatus::Failed) {
            return Ok(None);
        }
        Ok(Some(self.start(project, branch, Some(commit.to_owned()), true).await?))
    }

    /// The next job for `server`, if there is one: the oldest build of an app placed on it, placing waiting
    /// apps it is the best server for on the way.
    /// The next build for `server`, one of `team`'s, among the projects `ours` says are that team's (decision
    /// 0041): another team's builds are never placed on it or handed to it, and its team's are placed only on
    /// its team's servers.
    /// `ours` also says which jobs the server takes: an agent from before runs is never handed one (decision 0083).
    pub async fn claim(
        &self,
        server: &ServerId,
        team: &TeamId,
        ours: impl Fn(&Job) -> bool + Send + Sync,
    ) -> Result<Option<Job>, BuildError> {
        self.expire().await?;
        let now = self.clock.now();
        let waiting: Vec<Job> = self.jobs.waiting(now).await?.into_iter().filter(|job| ours(job)).collect();
        if waiting.is_empty() {
            return Ok(None);
        }
        let placing = Placing { servers: self.servers, clock: self.clock };
        // A rebuild is for the one server that asked for it, and places nothing.
        let deploys: Vec<Job> = waiting.into_iter().filter(|job| job.kind.only_for().is_none()).collect();
        let mine = placing.apps_for(server, team, &deploys).await?;
        let eligible = |job: &Job| {
            ours(job)
                && match job.kind.only_for() {
                    Some(asked) => asked == server,
                    None => mine.contains(&app_of(job)),
                }
        };
        Ok(self.jobs.claim(server, now, self.policy.lease, &eligible).await?)
    }

    pub async fn renew(&self, job: &JobId, server: &ServerId) -> Result<(), BuildError> {
        Ok(self.jobs.renew(job, server, self.clock.now(), self.policy.lease).await?)
    }

    /// An agent's report on a job it holds. Safe to retry: a repeated report of the outcome already accepted
    /// is applied again (idempotently); a report from an agent that lost the lease is refused.
    /// A skipped build's job succeeded: it did what it was asked (decision 0068).
    pub async fn report(
        &self,
        id: &JobId,
        server: &ServerId,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
    ) -> Result<Revision, BuildError> {
        let outcome = match &end {
            BuildEnd::Failed(reason) => Err(reason.clone()),
            BuildEnd::Ready | BuildEnd::Skipped(_) => Ok(()),
        };
        let job = match self.jobs.finish(id, server, self.clock.now(), outcome).await {
            Ok(job) => job,
            Err(JobQueueError::Lease(LeaseError::Finished)) => {
                let job = self.jobs.get(id).await?.ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
                if end.succeeded() != (job.lease.state == JobState::Succeeded) {
                    return Err(JobQueueError::Lease(LeaseError::Finished).into());
                }
                job
            }
            Err(error) => return Err(error.into()),
        };
        let skipped = match end {
            BuildEnd::Skipped(reason) => Some(reason),
            BuildEnd::Ready | BuildEnd::Failed(_) => None,
        };
        self.apply(&job, skipped, warnings, built).await
    }

    /// Fails the builds whose last attempt ran out of lease, and returns their revisions.
    pub async fn expire(&self) -> Result<Vec<RevisionId>, BuildError> {
        let mut failed = Vec::new();
        // A rebuild that ran out fails nothing: the deployment stands, and the server asks again.
        for job in
            self.jobs.expire(self.clock.now()).await?.into_iter().filter(|j| j.kind.only_for().is_none())
        {
            failed.push(self.apply(&job, None, Vec::new(), None).await?.id);
        }
        Ok(failed)
    }

    /// Ends a job's revision as its job ended: ready, or `skipped` when its server said the project's rules
    /// skipped it, if it succeeded; failed if not.
    async fn apply(
        &self,
        job: &Job,
        skipped: Option<String>,
        warnings: Vec<String>,
        built: Option<String>,
    ) -> Result<Revision, BuildError> {
        let (project, revision) = (job.kind.app().0, job.kind.revision());
        if !matches!(job.kind, JobKind::Build { again: None, .. }) {
            // Built again on a server that lacked it, or a command run against it: the deployment is as it was.
            return Ok(self.deployments().find(project, revision).await?);
        }
        let end = match &job.lease.state {
            JobState::Succeeded => skipped.map_or(BuildEnd::Ready, BuildEnd::Skipped),
            JobState::Failed { reason } => BuildEnd::Failed(reason.clone()),
            other => BuildEnd::Failed(format!("the build ended in an unexpected state: {other:?}")),
        };
        let deployments = self.deployments();
        Ok(deployments.finish(project, revision, end, warnings, built).await?)
    }
}

#[cfg(test)]
#[path = "builds_tests.rs"]
mod tests;
