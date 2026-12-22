//! One-off commands (decision 0083): a command run against a ready deployment, queued for the one server its app is
//! placed on and tried once (`specs/tla/RunOnceMC.cfg`), whose agent runs it in a copy of the build and reports how
//! it ended, under the lease it holds.

use weft_domain::{
    EnvTarget, Job, JobId, JobKind, JobState, Lease, LeaseError, Project, ProjectId, RUN_ATTEMPTS, Revision,
    RevisionId, RevisionStatus, RunCommand, RunEnd, RunState, ServerId, Timestamp,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::builds::{BuildError, BuildPolicy, Builds};
use crate::deployments::{DeployError, Deployments};
use crate::free_gate::Unbilled;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("{0}")]
    Queue(#[from] JobQueueError),
    #[error("{0}")]
    Deploy(#[from] DeployError),
    #[error("{0}")]
    Servers(#[from] ServerStoreError),
    #[error(
        "{project} has no deployment in production to run a command against: deploy it, or name a deployment"
    )]
    NoProduction { project: String },
    #[error("{revision} is {status}: a command runs against a ready deployment")]
    NotReady { revision: RevisionId, status: &'static str },
    #[error("no server runs {project}'s {environment} yet: a command runs on the server its app runs on")]
    NotPlaced { project: String, environment: &'static str },
    #[error("no run {0} in this project")]
    Unknown(JobId),
}

impl From<BuildError> for RunError {
    fn from(error: BuildError) -> Self {
        match error {
            BuildError::Queue(error) => Self::Queue(error),
            BuildError::Deploy(error) => Self::Deploy(error),
            BuildError::Servers(error) => Self::Servers(error),
            busy @ BuildError::Busy => Self::Deploy(DeployError::Unavailable(busy.to_string())),
        }
    }
}

/// A run, as its job has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: JobId,
    pub project: ProjectId,
    pub revision: RevisionId,
    pub environment: EnvTarget,
    pub command: RunCommand,
    pub server: ServerId,
    pub state: RunState,
    pub created_at: Timestamp,
}

impl Run {
    /// The run a job is, if it is one.
    pub fn of(job: &Job) -> Option<Self> {
        let JobKind::Run { run: _, project, revision, environment, command, server } = &job.kind else {
            return None;
        };
        Some(Self {
            id: job.id.clone(),
            project: project.clone(),
            revision: revision.clone(),
            environment: *environment,
            command: command.clone(),
            server: server.clone(),
            state: RunState::of(&job.lease.state),
            created_at: job.created_at,
        })
    }
}

#[derive(Debug)]
pub struct Runs<'a, Q, D, S, I: ?Sized, C: ?Sized> {
    pub jobs: &'a Q,
    pub deployments: &'a D,
    pub servers: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
    /// A run's lease and time limit are a build's.
    pub policy: BuildPolicy,
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
> Runs<'_, Q, D, S, I, C>
{
    fn deployments(&self) -> Deployments<'_, D, I, C> {
        Deployments { store: self.deployments, ids: self.ids, clock: self.clock }
    }

    /// Queues `command` against `deployment`, or production's when none is named, for the server its app runs on.
    pub async fn start(
        &self,
        project: &Project,
        deployment: Option<&RevisionId>,
        command: RunCommand,
    ) -> Result<Run, RunError> {
        let revision = self.deployment(project, deployment).await?;
        if revision.status != RevisionStatus::Ready {
            return Err(RunError::NotReady { revision: revision.id, status: status_word(revision.status) });
        }
        // The app it was made as first, whose server built it: production's may not have a promoted preview's build
        // yet (`specs/tla/Promotion.tla`).
        let placements = self.servers.placements_of(std::slice::from_ref(&project.id)).await?;
        let apps = self.deployments().runs_as(&revision).await?;
        let Some(placed) = apps.iter().find_map(|app| placements.iter().find(|p| p.environment == *app))
        else {
            let environment = revision.environment.as_str();
            return Err(RunError::NotPlaced { project: project.name.to_string(), environment });
        };
        let id =
            JobId::parse(&self.ids.next("run")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Run {
            run: id.clone(),
            project: project.id.clone(),
            revision: revision.id,
            environment: revision.environment,
            command,
            server: placed.server.clone(),
        };
        let lease = Lease::new(RUN_ATTEMPTS, self.policy.max_renewals);
        let job = crate::traced_jobs::Traced(self.jobs)
            .enqueue(Job { id, kind, lease, created_at: self.clock.now() })
            .await?;
        Run::of(&job)
            .ok_or_else(|| JobQueueError::Unavailable("a run was queued as something else".to_owned()).into())
    }

    /// The deployment a run is for: the one named, or production's.
    async fn deployment(&self, project: &Project, named: Option<&RevisionId>) -> Result<Revision, RunError> {
        let deployments = self.deployments();
        let id = match named {
            Some(id) => id.clone(),
            None => deployments
                .list(&project.id)
                .await?
                .production
                .ok_or_else(|| RunError::NoProduction { project: project.name.to_string() })?,
        };
        deployments.get(&project.id, &id).await?.ok_or_else(|| DeployError::UnknownRevision(id).into())
    }

    /// One of `project`'s runs. A run whose server went quiet is failed as it is read once its lease has run out,
    /// as the next claim would fail it: with one server in the pool, and that one quiet, no claim comes. The
    /// deployments whose builds ran out by then fail with it, and are answered beside it for their teams to be told.
    pub async fn get(&self, project: &ProjectId, id: &JobId) -> Result<(Run, crate::Ended), RunError> {
        let mut job = self.jobs.get(id).await?;
        let mut ended = crate::Ended::default();
        let ran_out = |job: &Job| job.kind.app().0 == project && job.lease.ran_out(self.clock.now());
        if job.as_ref().is_some_and(ran_out) {
            let (jobs, deployments, servers, ids, clock) =
                (self.jobs, self.deployments, self.servers, self.ids, self.clock);
            // Only what ran out is ended here, as failed: no gate is asked about that.
            let gate = Unbilled;
            ended =
                Builds { jobs, deployments, servers, ids, clock, policy: self.policy, gate }.expire().await?;
            job = self.jobs.get(id).await?;
        }
        job.as_ref()
            .and_then(Run::of)
            .filter(|run| &run.project == project)
            .map(|run| (run, ended))
            .ok_or_else(|| RunError::Unknown(id.clone()))
    }

    /// How a run ended, from the agent holding its lease. A repeated report of the end already kept is answered
    /// with the run again; a report from an agent that no longer holds the lease is refused.
    pub async fn report(&self, id: &JobId, server: &ServerId, end: &RunEnd) -> Result<Run, RunError> {
        let job = match crate::traced_jobs::Traced(self.jobs)
            .finish(id, server, self.clock.now(), end.outcome())
            .await
        {
            Ok(job) => job,
            Err(JobQueueError::Lease(LeaseError::Finished)) => {
                let job = self.jobs.get(id).await?.ok_or_else(|| RunError::Unknown(id.clone()))?;
                let kept = match &job.lease.state {
                    JobState::Succeeded => Ok(()),
                    JobState::Failed { reason } => Err(reason.clone()),
                    JobState::Queued | JobState::Leased { .. } => Err(String::new()),
                };
                if kept != end.outcome() {
                    return Err(JobQueueError::Lease(LeaseError::Finished).into());
                }
                job
            }
            Err(error) => return Err(error.into()),
        };
        Run::of(&job).ok_or_else(|| RunError::Unknown(id.clone()))
    }
}

const fn status_word(status: RevisionStatus) -> &'static str {
    match status {
        RevisionStatus::Building => "still building",
        RevisionStatus::Ready => "ready",
        RevisionStatus::Failed => "a failed build",
        RevisionStatus::Skipped => "a skipped deploy, never built",
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
