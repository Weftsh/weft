//! Builds on customers' servers: a deploy becomes a revision and a build job; agents claim, renew and report
//! on jobs under leases (`specs/tla/JobLease.tla`); a report moves the revision to ready or failed.

use std::time::Duration;

use weft_domain::{
    Job, JobId, JobKind, JobState, Lease, LeaseError, Project, Revision, RevisionId, RevisionStatus, ServerId,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError};

use crate::deployments::{DeployError, Deployments};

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
}

#[derive(Debug)]
pub struct Builds<'a, Q, D, I: ?Sized, C: ?Sized> {
    pub jobs: &'a Q,
    pub deployments: &'a D,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: BuildPolicy,
    pub production_branch: &'a str,
}

impl<Q: JobQueue, D: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Builds<'_, Q, D, I, C> {
    fn deployments(&self) -> Deployments<'_, D, I, C> {
        Deployments { store: self.deployments, ids: self.ids, clock: self.clock }
    }

    /// A deploy: a building revision, and the job that builds it on a server.
    pub async fn deploy(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let revision = self.deployments().start(project, branch, commit.clone()).await?;
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: revision.id.clone(),
            repo: project.repo.clone(),
            branch: branch.to_owned(),
            commit,
            root: project.root.clone(),
        };
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        let job = self.jobs.enqueue(Job { id, kind, lease, created_at: self.clock.now() }).await?;
        Ok((revision, job))
    }

    /// A deploy of a pushed commit, unless the branch's newest deployment is that commit already and did not
    /// fail: GitHub may deliver one push more than once, and a redelivery must not build it twice.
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
        Ok(Some(self.deploy(project, branch, Some(commit.to_owned())).await?))
    }

    /// The next job for `server`, if there is one.
    pub async fn claim(&self, server: &ServerId) -> Result<Option<Job>, BuildError> {
        self.expire().await?;
        Ok(self.jobs.claim(server, self.clock.now(), self.policy.lease).await?)
    }

    pub async fn renew(&self, job: &JobId, server: &ServerId) -> Result<(), BuildError> {
        Ok(self.jobs.renew(job, server, self.clock.now(), self.policy.lease).await?)
    }

    /// An agent's report on a job it holds. Safe to retry: a repeated report of the outcome already accepted
    /// is applied again (idempotently); a report from an agent that lost the lease is refused.
    pub async fn report(
        &self,
        id: &JobId,
        server: &ServerId,
        outcome: Result<(), String>,
        warnings: Vec<String>,
    ) -> Result<Revision, BuildError> {
        let job = match self.jobs.finish(id, server, self.clock.now(), outcome.clone()).await {
            Ok(job) => job,
            Err(JobQueueError::Lease(LeaseError::Finished)) => {
                let job = self.jobs.get(id).await?.ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
                if outcome.is_ok() != (job.lease.state == JobState::Succeeded) {
                    return Err(JobQueueError::Lease(LeaseError::Finished).into());
                }
                job
            }
            Err(error) => return Err(error.into()),
        };
        self.apply(&job, warnings).await
    }

    /// Fails the builds whose last attempt ran out of lease, and returns their revisions.
    pub async fn expire(&self) -> Result<Vec<RevisionId>, BuildError> {
        let mut failed = Vec::new();
        for job in self.jobs.expire(self.clock.now()).await? {
            failed.push(self.apply(&job, Vec::new()).await?.id);
        }
        Ok(failed)
    }

    async fn apply(&self, job: &Job, warnings: Vec<String>) -> Result<Revision, BuildError> {
        let JobKind::Build { project, revision, .. } = &job.kind;
        let outcome = match &job.lease.state {
            JobState::Succeeded => Ok(()),
            JobState::Failed { reason } => Err(reason.clone()),
            other => Err(format!("the build ended in an unexpected state: {other:?}")),
        };
        Ok(self.deployments().finish(project, revision, outcome, warnings, self.production_branch).await?)
    }
}

#[cfg(test)]
#[path = "builds_tests.rs"]
mod tests;
