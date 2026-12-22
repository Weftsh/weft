//! Builds on customers' servers: a deploy becomes a revision and a build job; agents claim, renew and report
//! on jobs under leases (`specs/tla/JobLease.tla`); a report moves the revision to ready, failed or skipped. A server
//! is handed only builds of apps placed on it (`placing`, `specs/tla/Placement.tla`), since an app runs where
//! it is built.

use weft_domain::{
    BuildEnd, EnvTarget, GitHubIds, Job, JobId, JobKind, JobState, Lease, LeaseError, NoPlacement, Project,
    ProjectId, Revision, RevisionId, RevisionStatus, ServerId, TeamId, built_on,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::builds_kept::kept_message;
use crate::deployments::{DeployError, Deployments, check};
use crate::placing::{Placing, app_of};

pub use crate::build_policy::BuildPolicy;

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

/// A claim: the job handed out, if any, whether it queued a prebuild (decision 0094), and the deployments it failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claim {
    pub job: Option<Job>,
    pub queued_ahead: bool,
    pub ended: crate::Ended,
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

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
> Builds<'_, Q, D, S, I, C>
{
    pub(crate) fn deployments(&self) -> Deployments<'_, D, I, C> {
        Deployments { store: self.deployments, ids: self.ids, clock: self.clock }
    }

    /// A deploy someone asked for (decision 0068): keeps GitHub's word of its commit (0142) and that commit's
    /// message when an earlier revision of it has one (0199).
    pub async fn deploy(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let revisions = self.deployments().list(&project.id).await?.revisions;
        let github = GitHubIds::kept(&revisions, branch, commit.as_deref());
        let message = kept_message(&revisions, branch, commit.as_deref());
        self.start(project, branch, commit, false, github, message).await
    }

    /// A deploy, `pushed` when a push started it (may skip), with GitHub's word and the commit message (0199).
    async fn start(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        pushed: bool,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let id = self.deployments().next_id()?;
        self.start_as(project, branch, commit, pushed, id, github, commit_message).await
    }

    /// A deploy as the revision `id`, made beforehand.
    #[allow(clippy::too_many_arguments)] // pushed, github and commit_message stay named beside the revision id
    pub(crate) async fn start_as(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        pushed: bool,
        id: RevisionId,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let revision =
            self.deployments().start_as(project, branch, commit.clone(), id, github, commit_message).await?;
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
        let job = crate::traced_jobs::Traced(self.jobs)
            .enqueue(Job { id, kind, lease, created_at: self.clock.now() })
            .await?;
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
    /// the project's rules skipped. `message` is the push's commit message when GitHub said one (decision 0199).
    pub async fn deploy_push(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
        said: GitHubIds,
        message: Option<&str>,
    ) -> Result<Option<(Revision, Job)>, BuildError> {
        let list = self.deployments().list(&project.id).await?;
        let newest = list.revisions.iter().find(|r| r.branch == branch);
        if newest.is_some_and(|r| r.commit.as_deref() == Some(commit) && r.status != RevisionStatus::Failed) {
            return Ok(None);
        }
        let message =
            message.map(str::to_owned).or_else(|| kept_message(&list.revisions, branch, Some(commit)));
        Ok(Some(self.start(project, branch, Some(commit.to_owned()), true, Some(said), message).await?))
    }

    /// The next job for `server`, one of `team`'s, among the jobs `ours` takes, for a team with no bucket of its own.
    pub async fn claim(
        &self,
        server: &ServerId,
        team: &TeamId,
        ours: impl Fn(&Job) -> bool + Send + Sync,
    ) -> Result<Option<Job>, BuildError> {
        Ok(self.claim_for(server, team, false, ours).await?.job)
    }

    /// The next job for `server`, if there is one: the oldest build of an app placed on it, placing waiting apps it
    /// is the best server for on the way, among the jobs `ours` says are its team's to take (decision 0041): another
    /// team's builds are never placed on it or handed to it, and an agent from before runs is never handed one
    /// (decision 0083). With `bucket`, the team's own, a server without `build` hands its builds over to an online
    /// build server (decision 0094): its deploy's job waits while a prebuild is queued or running, and a build
    /// server is handed the prebuild while the deploy's job waits.
    pub async fn claim_for(
        &self,
        server: &ServerId,
        team: &TeamId,
        bucket: bool,
        ours: impl Fn(&Job) -> bool + Send + Sync,
    ) -> Result<Claim, BuildError> {
        let mut ended = self.expire().await?;
        let now = self.clock.now();
        let waiting: Vec<Job> = self.jobs.waiting(now).await?.into_iter().filter(|job| ours(job)).collect();
        if waiting.is_empty() {
            return Ok(Claim { ended, ..Claim::default() });
        }
        let placing = Placing { servers: self.servers, clock: self.clock };
        // A rebuild is for the one server that asked for it, and a prebuild for any build server: neither places.
        let deploys: Vec<Job> = waiting.iter().filter(|job| job.kind.is_deploy()).cloned().collect();
        let mut mine = placing.apps_for(server, team, &deploys).await?;
        self.hand_to_move_target(server, &deploys, &mut mine).await?;
        let records = self.servers.list(team).await?;
        let here: Vec<&Job> = deploys.iter().filter(|job| mine.contains(&app_of(job))).collect();
        let ahead = self.ahead(server, &records, bucket, &waiting, &here).await?;
        let eligible = |job: &Job| {
            ours(job)
                && ahead.allows(job)
                && match job.kind.only_for() {
                    Some(asked) => asked == server,
                    None => job.kind.is_ahead() || mine.contains(&app_of(job)),
                }
        };
        // A job closed with no work as it is claimed makes way for the next: at most every job that waited.
        for _ in 0..=waiting.len() {
            let Some(claimed) = crate::traced_jobs::Traced(self.jobs)
                .claim(server, now, self.policy.lease, &eligible)
                .await?
            else {
                break;
            };
            if let Some(job) = self.settle(server, claimed, &ahead, &mut ended).await? {
                return Ok(Claim { job: Some(job), queued_ahead: ahead.queued, ended });
            }
        }
        Ok(Claim { job: None, queued_ahead: ahead.queued, ended })
    }

    pub async fn renew(&self, job: &JobId, server: &ServerId) -> Result<(), BuildError> {
        let now = self.clock.now();
        match self.jobs.renew(job, server, now, self.policy.lease).await {
            Ok(()) => Ok(()),
            Err(JobQueueError::Lease(LeaseError::TimeLimit)) => {
                // Still calling: fail as a time limit, not as "the server stopped responding".
                match crate::traced_jobs::Traced(self.jobs)
                    .finish(job, server, now, Err(weft_domain::RAN_TOO_LONG.to_owned()))
                    .await
                {
                    Ok(finished) => {
                        self.apply(&finished, None, Vec::new(), None, None).await?;
                    }
                    Err(JobQueueError::Lease(LeaseError::Finished | LeaseError::NotHolder)) => {}
                    Err(error) => return Err(error.into()),
                }
                Err(JobQueueError::Lease(LeaseError::TimeLimit).into())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// An app with nothing routed yet that is moving builds on the server it moves to, not the one it leaves, so a
    /// target that stages nothing still gets its first build and the move can go on. An app already routed keeps
    /// building where it is placed until the switch.
    async fn hand_to_move_target(
        &self,
        server: &ServerId,
        deploys: &[Job],
        mine: &mut std::collections::BTreeSet<(ProjectId, EnvTarget)>,
    ) -> Result<(), BuildError> {
        let moving = self.servers.moving().await?;
        let holding: Vec<_> = moving.iter().filter(|m| m.phase.holds_room()).collect();
        if holding.is_empty() {
            return Ok(());
        }
        let mut apps: Vec<(ProjectId, EnvTarget)> = Vec::new();
        for app in deploys.iter().map(app_of) {
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
        for (project, environment) in apps {
            let Some(moving) = holding
                .iter()
                .find(|m| m.project == project && m.environment == environment)
                .filter(|m| &m.from == server || &m.to == server)
            else {
                continue;
            };
            // Placed on the server it leaves: otherwise it is not that move's app to hand over.
            let placed_on_from = self
                .servers
                .placements()
                .await?
                .iter()
                .any(|p| p.project == project && p.environment == environment && p.server == moving.from);
            if !placed_on_from || !self.nothing_routed(&project, environment).await? {
                continue;
            }
            if moving.from == *server {
                mine.remove(&(project.clone(), environment));
            }
            if moving.to == *server {
                mine.insert((project, environment));
            }
        }
        Ok(())
    }

    /// Whether nothing of `project`'s `environment` is routed: no revision of it is ready, so no server's routing
    /// table names it, and a move of it is seen by neither server.
    async fn nothing_routed(&self, project: &ProjectId, environment: EnvTarget) -> Result<bool, BuildError> {
        let list = self.deployments().list(project).await?;
        let ready = |r: &&Revision| r.status == RevisionStatus::Ready && r.environment == environment;
        let production_live = environment == EnvTarget::Production && list.production.is_some();
        Ok(!production_live && !list.revisions.iter().any(|r| ready(&r)))
    }

    /// An agent's report on a job it holds. Safe to retry: a repeated report of the outcome already accepted
    /// is applied again (idempotently); a report from an agent that lost the lease is refused.
    /// A skipped build's job succeeded: it did what it was asked (decision 0068). A prebuild that failed says which
    /// build server it failed on (decision 0094).
    pub async fn report(
        &self,
        id: &JobId,
        server: &ServerId,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let outcome = match &end {
            BuildEnd::Failed(reason) => {
                let ahead = self.jobs.get(id).await?.is_some_and(|job| job.kind.is_ahead());
                Err(if ahead { built_on(server, reason) } else { reason.clone() })
            }
            BuildEnd::Ready | BuildEnd::Skipped(_) => Ok(()),
        };
        let job =
            match crate::traced_jobs::Traced(self.jobs).finish(id, server, self.clock.now(), outcome).await {
                Ok(job) => job,
                Err(JobQueueError::Lease(LeaseError::Finished)) => {
                    let job =
                        self.jobs.get(id).await?.ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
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
        self.apply(&job, skipped, warnings, built, commit_message).await
    }

    /// Fails the builds whose last attempt ran out of lease, and returns the revisions that failed with them.
    pub async fn expire(&self) -> Result<crate::Ended, BuildError> {
        let mut failed = Vec::new();
        // A rebuild that ran out fails nothing: the deployment stands, and the server asks again.
        for job in crate::traced_jobs::Traced(self.jobs)
            .expire(self.clock.now())
            .await?
            .into_iter()
            .filter(|j| j.kind.only_for().is_none())
        {
            let revision = self.apply(&job, None, Vec::new(), None, None).await?;
            if revision.status == RevisionStatus::Failed {
                failed.push(revision);
            }
        }
        Ok(crate::Ended(failed))
    }

    /// Ends a job's revision as its job ended: ready, or `skipped` when its server said the project's rules
    /// skipped it, if it succeeded; failed if not.
    async fn apply(
        &self,
        job: &Job,
        skipped: Option<String>,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        if job.kind.is_ahead() {
            return self.apply_ahead(job, skipped, warnings, built, self.clock.now()).await;
        }
        let (project, revision) = (job.kind.app().0, job.kind.revision());
        if !job.kind.is_deploy() {
            // Built again on a server that lacked it, or a command run against it: the deployment is as it was.
            return Ok(self.deployments().find(project, revision).await?);
        }
        let end = match &job.lease.state {
            JobState::Succeeded => skipped.map_or(BuildEnd::Ready, BuildEnd::Skipped),
            JobState::Failed { reason } => BuildEnd::Failed(reason.clone()),
            other => BuildEnd::Failed(format!("the build ended in an unexpected state: {other:?}")),
        };
        let deployments = self.deployments();
        Ok(deployments.finish(project, revision, end, warnings, built, commit_message).await?)
    }
}

#[cfg(test)]
#[path = "builds_tests.rs"]
mod tests;
