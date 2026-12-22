//! Background jobs (decision 0057): a payload POSTed to a path of a project's production once it is due, and
//! again after a backoff until the app answers 2xx or the job's attempts run out.
//!
//! A job waits until it is due; the agent of production's server claims it for a lease, delivers it and reports
//! the answer. The store takes a report only for the attempt it holds, even after that lease ran out, until
//! another delivery has been handed the job; a lease that runs out with no report counts as a failed attempt.
//! `specs/tla/BackgroundJobs.tla` models agents crashing, losing the network and answering late.

use std::time::Duration;

use crate::ids::{ProjectId, ServerId, TeamId};
use crate::text::without_nul;
use crate::time::Timestamp;

/// The most a payload may weigh.
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
/// The longest path a job may be sent to.
pub const MAX_PATH_BYTES: usize = 1024;
/// The longest a job may wait before its first delivery.
pub const MAX_DELAY: Duration = Duration::from_secs(30 * 86_400);
pub const DEFAULT_ATTEMPTS: u32 = 5;
pub const MAX_ATTEMPTS: u32 = 10;
/// How long the app has to answer a delivery.
pub const DELIVERY_LIMIT: Duration = Duration::from_secs(300);
/// How long a delivery is leased: the app's time and a margin for the report to arrive.
pub const DELIVERY_LEASE: Duration = Duration::from_secs(330);
/// The most jobs one project may have waiting or being delivered at once.
pub const MOST_WAITING: u64 = 10_000;
/// How long a done job is kept, and a dead one.
pub const KEEP_DONE: Duration = Duration::from_secs(7 * 86_400);
pub const KEEP_DEAD: Duration = Duration::from_secs(30 * 86_400);
/// The waits after each failed attempt, the last repeated for any after it.
pub const BACKOFF: [Duration; 5] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(1_800),
    Duration::from_secs(7_200),
];

/// How long a job waits after its `failed`th attempt failed.
pub fn backoff(failed: u32) -> Duration {
    let at = usize::try_from(failed.saturating_sub(1)).unwrap_or(usize::MAX).min(BACKOFF.len() - 1);
    BACKOFF.get(at).copied().unwrap_or(Duration::from_secs(7_200))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobInputError {
    #[error("a job's path starts with `/`, as `/api/email` does")]
    PathNotAbsolute,
    #[error("a job's path is at most {MAX_PATH_BYTES} characters")]
    PathTooLong,
    #[error(
        "a job's path is printable ASCII with no spaces, `#` or `\\` (percent-encode anything else), and does not \
         start with `//`"
    )]
    PathCharacters,
    #[error("a job's payload is at most 64 KiB")]
    PayloadTooLarge,
    #[error("a job waits at most 30 days before its first delivery (`delay` is in seconds)")]
    DelayTooLong,
    #[error("a job is delivered between 1 and {MAX_ATTEMPTS} times")]
    Attempts,
}

/// Where in the app a job is POSTed: a path and query, as the app's router reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobPath(String);

impl JobPath {
    pub fn parse(text: &str) -> Result<Self, JobInputError> {
        if !text.starts_with('/') {
            return Err(JobInputError::PathNotAbsolute);
        }
        if text.len() > MAX_PATH_BYTES {
            return Err(JobInputError::PathTooLong);
        }
        let printable = text.bytes().all(|b| b.is_ascii_graphic() && b != b'#' && b != b'\\');
        if !printable || text.starts_with("//") {
            return Err(JobInputError::PathCharacters);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a job asks for, checked: where, what, when, and how often at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRequest {
    pub path: JobPath,
    pub payload: String,
    pub delay: Duration,
    pub max_attempts: u32,
}

impl JobRequest {
    pub fn new(
        path: &str,
        payload: String,
        delay: Option<Duration>,
        attempts: Option<u32>,
    ) -> Result<Self, JobInputError> {
        let path = JobPath::parse(path)?;
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err(JobInputError::PayloadTooLarge);
        }
        let delay = delay.unwrap_or_default();
        if delay > MAX_DELAY {
            return Err(JobInputError::DelayTooLong);
        }
        let max_attempts = attempts.unwrap_or(DEFAULT_ATTEMPTS);
        if !(1..=MAX_ATTEMPTS).contains(&max_attempts) {
            return Err(JobInputError::Attempts);
        }
        Ok(Self { path, payload, delay, max_attempts })
    }
}

/// How one delivery went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The app answered with this status.
    Answered(u16),
    /// It did not answer: why, in a line (no connection, no answer in time, no report from the server).
    Unanswered(String),
}

impl Outcome {
    pub const fn ok(&self) -> bool {
        matches!(self, Self::Answered(200..=299))
    }

    /// As a person reads it: "answered 500", "no answer: connection refused".
    pub fn describe(&self) -> String {
        match self {
            Self::Answered(status) => format!("answered {status}"),
            Self::Unanswered(why) => format!("no answer: {why}"),
        }
    }
}

/// The last delivery's outcome, and which attempt it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastAnswer {
    pub at: Timestamp,
    pub attempt: u32,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryState {
    Waiting { due: Timestamp },
    Delivering { server: ServerId, until: Timestamp },
    Done { at: Timestamp },
    Dead { at: Timestamp },
}

impl DeliveryState {
    /// One word for where it stands: `waiting`, `delivering`, `done` or `dead`.
    pub const fn word(&self) -> &'static str {
        match self {
            Self::Waiting { .. } => "waiting",
            Self::Delivering { .. } => "delivering",
            Self::Done { .. } => "done",
            Self::Dead { .. } => "dead",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryError {
    #[error("the job is not due yet, or is not waiting")]
    NotClaimable,
    #[error("this server's delivery is not the one the job holds")]
    NotHeld,
}

/// A job's deliveries: where it stands, how many it had and may have, and how the last went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub state: DeliveryState,
    pub attempts: u32,
    pub max_attempts: u32,
    pub last: Option<LastAnswer>,
}

impl Delivery {
    pub const fn new(due: Timestamp, max_attempts: u32) -> Self {
        Self { state: DeliveryState::Waiting { due }, attempts: 0, max_attempts, last: None }
    }

    pub fn claimable(&self, now: Timestamp) -> bool {
        matches!(self.state, DeliveryState::Waiting { due } if due <= now)
            && self.attempts < self.max_attempts
    }

    /// Hands the job to `server` for one delivery; the attempt's number, which its report names.
    pub fn claim(&mut self, server: &ServerId, now: Timestamp) -> Result<u32, DeliveryError> {
        if !self.claimable(now) {
            return Err(DeliveryError::NotClaimable);
        }
        self.attempts += 1;
        self.state = DeliveryState::Delivering { server: server.clone(), until: now.plus(DELIVERY_LEASE) };
        Ok(self.attempts)
    }

    /// Takes `server`'s report of `attempt` while the job still holds that delivery, its lease run out or not.
    pub fn report(
        &mut self,
        server: &ServerId,
        attempt: u32,
        outcome: Outcome,
        now: Timestamp,
    ) -> Result<(), DeliveryError> {
        let held =
            matches!(&self.state, DeliveryState::Delivering { server: holder, .. } if holder == server);
        if !held || attempt != self.attempts {
            return Err(DeliveryError::NotHeld);
        }
        self.settle(outcome, now, now);
        Ok(())
    }

    /// A delivery whose lease ran out with no report counts as a failed attempt, as if it failed when its
    /// lease ended. Returns whether it did.
    pub fn lapse(&mut self, now: Timestamp) -> bool {
        let DeliveryState::Delivering { until, .. } = self.state else { return false };
        if now < until {
            return false;
        }
        let why = "the server sent no report within the delivery's lease".to_owned();
        self.settle(Outcome::Unanswered(why), until, now);
        true
    }

    /// After a delivery: done, waiting out a backoff counted from `failed_at`, or dead after the last attempt.
    fn settle(&mut self, outcome: Outcome, failed_at: Timestamp, now: Timestamp) {
        self.state = if outcome.ok() {
            DeliveryState::Done { at: now }
        } else if self.attempts < self.max_attempts {
            DeliveryState::Waiting { due: failed_at.plus(backoff(self.attempts)) }
        } else {
            DeliveryState::Dead { at: now }
        };
        let outcome = match outcome {
            Outcome::Unanswered(why) => Outcome::Unanswered(without_nul(why)),
            answered @ Outcome::Answered(_) => answered,
        };
        self.last = Some(LastAnswer { at: now, attempt: self.attempts, outcome });
    }

    /// When a done or dead job may be dropped; never for one still waiting or being delivered.
    pub fn kept_until(&self) -> Option<Timestamp> {
        match self.state {
            DeliveryState::Done { at } => Some(at.plus(KEEP_DONE)),
            DeliveryState::Dead { at } => Some(at.plus(KEEP_DEAD)),
            DeliveryState::Waiting { .. } | DeliveryState::Delivering { .. } => None,
        }
    }
}

/// A job a project queued, and its deliveries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundJob {
    pub id: crate::ids::BackgroundJobId,
    pub team: TeamId,
    pub project: ProjectId,
    pub path: JobPath,
    pub payload: String,
    pub created_at: Timestamp,
    pub delivery: Delivery,
}

impl BackgroundJob {
    pub fn new(
        id: crate::ids::BackgroundJobId,
        team: TeamId,
        project: ProjectId,
        request: JobRequest,
        now: Timestamp,
    ) -> Self {
        let delivery = Delivery::new(now.plus(request.delay), request.max_attempts);
        Self { id, team, project, path: request.path, payload: request.payload, created_at: now, delivery }
    }
}

#[cfg(test)]
#[path = "background_job_tests.rs"]
mod tests;
