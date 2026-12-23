//! Jobs the control plane hands to agents (build, run, freeze, restore), with leases.
//!
//! An agent claims a job for a lease and renews it while it works. A lease that runs out puts the job back
//! for another agent, until it has been tried `max_attempts` times. Only the agent holding the current lease
//! can renew or finish a job, so an agent that went quiet and came back cannot report over its successor, and once the
//! job has finished only the agent that finished it is told so, to retry a report whose answer it never got.
//! `specs/tla/JobLease.tla` models agents claiming, renewing, finishing and going quiet at once.

use std::time::Duration;

use crate::env::EnvTarget;
use crate::ids::{JobId, ProjectId, RevisionId, ServerId};
use crate::project::{RepoRef, RootDirectory};
use crate::run::RunCommand;
use crate::text::without_nul;
use crate::time::Timestamp;

#[path = "job_beside.rs"]
mod beside;
pub use beside::{Prebuild, deploy_key, prebuild_key};

/// What a job asks an agent to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    /// Build a revision on the agent's server from its repository, in the project's root directory as it
    /// was when the deploy started.
    Build {
        project: ProjectId,
        revision: RevisionId,
        repo: RepoRef,
        branch: String,
        /// Production's or a preview, as its revision was deployed (decision 0065).
        environment: EnvTarget,
        commit: Option<String>,
        root: Option<RootDirectory>,
        /// Started by a push, so the project's own rules may skip it (decision 0068); a deploy someone asked for
        /// builds whatever they say.
        pushed: bool,
        /// Set when a revision is built again on one server that lacks its build; none for a deploy.
        again: Option<Rebuild>,
        /// A prebuild (decision 0094): the deploy's revision built ahead on one of the team's build servers and
        /// kept in its bucket, for the app's server to take; it runs nowhere and ends no deployment by itself.
        ahead: bool,
    },
    /// Run a one-off command against a deployment (decision 0083), on the one server that runs its app, in a copy of
    /// its build with its variables. `run` is the job's own id, so each run is work of its own.
    Run {
        run: JobId,
        project: ProjectId,
        revision: RevisionId,
        /// Production's or a preview, as the deployment was made: who may ask for it (`Guard::Run`).
        environment: EnvTarget,
        command: RunCommand,
        server: ServerId,
    },
}

/// A revision built again, from the commit it was first built from, on the one server that lacks its build:
/// one whose data folder is new, and in time one an app moves to. It changes nothing about the deployment, only
/// that server takes it, and it never places an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebuild {
    pub server: ServerId,
    /// The data folder the server asked from, so a server that loses its folder again is answered again.
    pub folder: String,
    /// The round it was asked in (`Rebuild::round_at`), so one that gave up is asked for again in the next
    /// (decision 0039, `specs/tla/Rebuild.tla`).
    pub round: u64,
}

/// Why a job whose last attempt ran out of lease failed.
pub const STOPPED_RESPONDING: &str = "the server stopped responding on every attempt";

/// Why a job failed when its renewals were used up: the agent was still calling, the build just took too long.
pub const RAN_TOO_LONG: &str = "the job ran longer than its time limit";

/// Why a build fails that ended well with its server's report of it lost, once it may be tried no more
/// (`Lease::again`).
pub const REPORT_LOST: &str =
    "the server's report of this build was lost, and it was tried as often as it may be: deploy it again";

/// How long a rebuild that gave up waits before it is asked for again: a round of the clock.
pub const REBUILD_ROUND: Duration = Duration::from_secs(600);

/// The most deploys and runs of one project that wait for a server, or run, at once. One more is refused until one of
/// them has ended, so a team whose servers are away never queues without end on a control plane it shares.
pub const MOST_WAITING_JOBS: usize = 100;

/// How long after a job was made the server that did it may still keep what it made (`Job::is_by`): what a build
/// keeps for the next one is sent once it is reported, in turn behind other uploads.
pub const KEEPS_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);

impl Rebuild {
    /// The round of the clock `now` falls in.
    pub fn round_at(now: Timestamp) -> u64 {
        let round = u64::try_from(REBUILD_ROUND.as_millis()).unwrap_or(u64::MAX);
        now.as_millis() / round.max(1)
    }
}

impl JobKind {
    /// Enqueueing the same work twice yields one job: the key names the work, not the attempt.
    pub fn idempotency_key(&self) -> String {
        match self {
            Self::Build { revision, again: None, ahead: true, .. } => prebuild_key(revision),
            Self::Build { revision, again: None, ahead: false, .. } => deploy_key(revision),
            Self::Build { revision, again: Some(again), .. } => {
                format!("rebuild:{revision}:{}:{}:{}", again.server, again.folder, again.round)
            }
            Self::Run { run, .. } => format!("run:{run}"),
        }
    }

    /// Work of which at most one job is queued or running at once, whatever its round: a rebuild's revision,
    /// server and folder, so a slow rebuild is not queued again beside itself. None for a deploy's build,
    /// which its idempotency key already makes one.
    pub fn pending_key(&self) -> Option<String> {
        match self {
            Self::Build { again: None, .. } | Self::Run { .. } => None,
            Self::Build { revision, again: Some(again), .. } => {
                Some(format!("rebuild:{revision}:{}:{}", again.server, again.folder))
            }
        }
    }

    /// The server a rebuild or a run is for; none for a deploy's build, which goes where its app is placed, nor for
    /// a prebuild, which any of the team's build servers may take.
    pub fn only_for(&self) -> Option<&ServerId> {
        match self {
            Self::Build { again, .. } => again.as_ref().map(|again| &again.server),
            Self::Run { server, .. } => Some(server),
        }
    }

    /// The app the job is for: its project, and production or previews, as its deployment was made.
    pub fn app(&self) -> (&ProjectId, EnvTarget) {
        match self {
            Self::Build { project, environment, .. } | Self::Run { project, environment, .. } => {
                (project, *environment)
            }
        }
    }

    /// The deployment the job builds or runs a command against.
    pub fn revision(&self) -> &RevisionId {
        match self {
            Self::Build { revision, .. } | Self::Run { revision, .. } => revision,
        }
    }

    /// What the job is, in a word, for its span and its telemetry event (decision 0172).
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Build { again: Some(_), .. } => "rebuild",
            Self::Build { ahead: true, .. } => "prebuild",
            Self::Build { .. } => "build",
            Self::Run { .. } => "run",
        }
    }

    /// Whether a person, a program or a push asked for the job, and so may ask for any number
    /// (`MOST_WAITING_JOBS`): a deploy or a run. A rebuild or a prebuild is Weft's own, one for what needs it.
    pub const fn is_asked_for(&self) -> bool {
        self.is_deploy() || self.is_run()
    }

    pub const fn is_run(&self) -> bool {
        matches!(self, Self::Run { .. })
    }

    /// A prebuild (decision 0094).
    pub const fn is_ahead(&self) -> bool {
        matches!(self, Self::Build { ahead: true, .. })
    }

    /// A deploy's own build: neither a rebuild, a prebuild nor a run. It ends its deployment.
    pub const fn is_deploy(&self) -> bool {
        matches!(self, Self::Build { again: None, ahead: false, .. })
    }

    /// The prebuild of a deploy's build: the same work, built ahead (decision 0094); none for any other job.
    pub fn ahead(&self) -> Option<Self> {
        if !self.is_deploy() {
            return None;
        }
        let mut ahead = self.clone();
        if let Self::Build { ahead: built_ahead, .. } = &mut ahead {
            *built_ahead = true;
        }
        Some(ahead)
    }
}

/// A job and its lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: JobId,
    pub kind: JobKind,
    pub lease: Lease,
    pub created_at: Timestamp,
}

impl Job {
    /// Whether `server` does this job, holding its lease, or did it: the job succeeded under its lease, made no longer
    /// than `KEEPS_WITHIN` ago.
    pub fn is_by(&self, server: &ServerId, now: Timestamp) -> bool {
        match &self.lease.state {
            JobState::Leased { server: holder, until } => holder == server && now < *until,
            JobState::Succeeded => {
                self.lease.ended_by.as_ref() == Some(server) && now < self.created_at.plus(KEEPS_WITHIN)
            }
            JobState::Queued | JobState::Failed { .. } => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Leased { server: ServerId, until: Timestamp },
    Succeeded,
    Failed { reason: String },
}

/// A job's progress, separate from what it does, so the lease rules are the same for every kind of job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub state: JobState,
    pub attempts: u32,
    pub max_attempts: u32,
    /// Renewals in the current attempt; capped, so a hung job cannot hold its lease for ever.
    pub renewals: u32,
    pub max_renewals: u32,
    /// The server whose lease the job ended under, once it has: the only one whose report of it may be a retry. None
    /// until then, and for a job that ended before this was kept.
    pub ended_by: Option<ServerId>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LeaseError {
    #[error("the job is not waiting for a server")]
    NotClaimable,
    #[error("this server no longer holds the job's lease")]
    NotHolder,
    #[error("the job has already finished")]
    Finished,
    #[error("the job ran out of time: its lease can no longer be renewed")]
    TimeLimit,
}

impl Lease {
    pub const fn new(max_attempts: u32, max_renewals: u32) -> Self {
        Self { state: JobState::Queued, attempts: 0, max_attempts, renewals: 0, max_renewals, ended_by: None }
    }

    /// The server that holds the lease, while it lives at `now`.
    pub fn holder(&self, now: Timestamp) -> Option<&ServerId> {
        match &self.state {
            JobState::Leased { server, until } if now < *until => Some(server),
            _ => None,
        }
    }

    /// Whether `claim` would succeed at `now`: queued, or leased to someone whose lease has run out.
    pub fn claimable(&self, now: Timestamp) -> bool {
        match &self.state {
            JobState::Queued => true,
            JobState::Leased { until, .. } => *until <= now && self.attempts < self.max_attempts,
            JobState::Succeeded | JobState::Failed { .. } => false,
        }
    }

    pub fn claim(&mut self, server: &ServerId, now: Timestamp, lease: Duration) -> Result<(), LeaseError> {
        if !self.claimable(now) {
            return Err(LeaseError::NotClaimable);
        }
        self.attempts += 1;
        self.renewals = 0;
        self.state = JobState::Leased { server: server.clone(), until: now.plus(lease) };
        Ok(())
    }

    /// Ends a job that waits in one step, as `server` says, with nothing done for it.
    pub fn close(
        &mut self,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<(), LeaseError> {
        self.claim(server, now, Duration::from_millis(1))?;
        self.finish(server, now, outcome)
    }

    /// Extends the lease of the server that holds it, while it still does and the job has time left.
    pub fn renew(&mut self, server: &ServerId, now: Timestamp, lease: Duration) -> Result<(), LeaseError> {
        self.check_holder(server, now)?;
        if self.renewals >= self.max_renewals {
            return Err(LeaseError::TimeLimit);
        }
        self.renewals += 1;
        self.state = JobState::Leased { server: server.clone(), until: now.plus(lease) };
        Ok(())
    }

    pub fn finish(
        &mut self,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<(), LeaseError> {
        self.check_holder(server, now)?;
        self.ended_by = Some(server.clone());
        self.state = match outcome {
            Ok(()) => JobState::Succeeded,
            Err(reason) => JobState::Failed { reason: without_nul(reason) },
        };
        Ok(())
    }

    /// A job that succeeded waits for a server again, what it did having been lost on the way; or fails, once it may be
    /// tried no more. Any other is refused.
    pub fn again(&mut self) -> Result<(), LeaseError> {
        if self.state != JobState::Succeeded {
            return Err(LeaseError::NotClaimable);
        }
        if self.attempts < self.max_attempts {
            (self.state, self.ended_by) = (JobState::Queued, None);
        } else {
            self.state = JobState::Failed { reason: REPORT_LOST.to_owned() };
        }
        Ok(())
    }

    /// How the job ended, in a word, for its telemetry event (decision 0172); none while it waits or runs.
    pub fn outcome(&self) -> Option<&'static str> {
        match &self.state {
            JobState::Succeeded => Some("succeeded"),
            JobState::Failed { reason } if reason == STOPPED_RESPONDING => Some("stopped_responding"),
            JobState::Failed { reason } if reason == RAN_TOO_LONG => Some("timed_out"),
            JobState::Failed { .. } => Some("failed"),
            JobState::Queued | JobState::Leased { .. } => None,
        }
    }

    /// Whether its last allowed attempt has run out of lease, which `expire` fails.
    pub fn ran_out(&self, now: Timestamp) -> bool {
        matches!(&self.state, JobState::Leased { until, .. } if *until <= now)
            && self.attempts >= self.max_attempts
    }

    /// Fails a job whose last allowed attempt ran out of lease. Returns whether it did.
    pub fn expire(&mut self, now: Timestamp) -> bool {
        if !self.ran_out(now) {
            return false;
        }
        let failed = JobState::Failed { reason: STOPPED_RESPONDING.to_owned() };
        if let JobState::Leased { server, .. } = std::mem::replace(&mut self.state, failed) {
            self.ended_by = Some(server);
        }
        true
    }

    fn check_holder(&self, server: &ServerId, now: Timestamp) -> Result<(), LeaseError> {
        match &self.state {
            JobState::Leased { server: holder, until } if holder == server && now < *until => Ok(()),
            JobState::Succeeded | JobState::Failed { .. } if self.ended_by.as_ref() == Some(server) => {
                Err(LeaseError::Finished)
            }
            _ => Err(LeaseError::NotHolder),
        }
    }
}

#[cfg(test)]
#[path = "job_tests.rs"]
mod tests;
