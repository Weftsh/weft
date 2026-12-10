//! Queuing and listing a project's background jobs (decision 0057): what a person or an app asked for, read as
//! the domain's rules allow, then kept by the store in one step, so a project never has more than
//! `MOST_WAITING` jobs waiting however many queue at once.

use std::time::Duration;

use weft_domain::{
    BackgroundJob, BackgroundJobId, JobInputError, JobRequest, MAX_ATTEMPTS, MOST_WAITING, Project,
};
use weft_ports::{BackgroundJobError, BackgroundJobStore, Clock, Ids};

/// The most jobs `list` shows: the newest.
pub const MOST_LISTED: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobsError {
    #[error(transparent)]
    Input(#[from] JobInputError),
    #[error("`delay` is a whole number of seconds, such as 60")]
    Delay,
    #[error("`attempts` is a whole number from 1 to {MAX_ATTEMPTS}")]
    Attempts,
    #[error(transparent)]
    Store(#[from] BackgroundJobError),
}

/// A job as people and apps write one: a path, the body each delivery carries, and `delay` (seconds) and
/// `attempts` as text, either left out for the defaults.
pub fn request(
    path: &str,
    payload: String,
    delay: Option<&str>,
    attempts: Option<&str>,
) -> Result<JobRequest, JobsError> {
    let delay = delay
        .map(|text| text.trim().parse::<u64>().map(Duration::from_secs).map_err(|_| JobsError::Delay))
        .transpose()?;
    let attempts =
        attempts.map(|text| text.trim().parse::<u32>().map_err(|_| JobsError::Attempts)).transpose()?;
    Ok(JobRequest::new(path, payload, delay, attempts)?)
}

/// A project's background jobs, over the store that keeps every project's.
#[derive(Debug)]
pub struct BackgroundJobs<'a, J: ?Sized, I: ?Sized, C: ?Sized> {
    pub jobs: &'a J,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<J: BackgroundJobStore + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> BackgroundJobs<'_, J, I, C> {
    /// Queues `request` for `project`'s production, due once its delay has passed.
    pub async fn enqueue(&self, project: &Project, request: JobRequest) -> Result<BackgroundJob, JobsError> {
        let id = BackgroundJobId::parse(&self.ids.next("bgj"))
            .map_err(|error| BackgroundJobError::Unavailable(error.to_string()))?;
        let job = BackgroundJob::new(id, project.team.clone(), project.id.clone(), request, self.clock.now());
        // An app's own background job, not Weft's job queue (decision 0172): its deliveries are the project's own list.
        // ast-grep-ignore: job-queue-untraced
        Ok(self.jobs.enqueue(job, MOST_WAITING).await?)
    }

    /// `project`'s newest jobs, newest first.
    pub async fn list(&self, project: &Project) -> Result<Vec<BackgroundJob>, JobsError> {
        Ok(self.jobs.list(&project.id, MOST_LISTED).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_delay_and_attempts_as_people_write_them() {
        let job = request("/api/email", "{}".to_owned(), Some(" 60 "), Some("3")).unwrap();
        assert_eq!(job.delay, Duration::from_secs(60));
        assert_eq!(job.max_attempts, 3);
        let defaults = request("/api/email", String::new(), None, None).unwrap();
        assert_eq!(defaults.delay, Duration::ZERO);
        assert_eq!(defaults.max_attempts, weft_domain::DEFAULT_ATTEMPTS);
    }

    #[test]
    fn refuses_a_delay_or_attempts_that_are_not_whole_numbers() {
        assert_eq!(request("/a", String::new(), Some("1m"), None), Err(JobsError::Delay));
        assert_eq!(request("/a", String::new(), Some("-5"), None), Err(JobsError::Delay));
        assert_eq!(request("/a", String::new(), None, Some("two")), Err(JobsError::Attempts));
        assert_eq!(
            request("/a", String::new(), None, Some("0")),
            Err(JobsError::Input(JobInputError::Attempts))
        );
        assert_eq!(
            request("a", String::new(), None, None),
            Err(JobsError::Input(JobInputError::PathNotAbsolute))
        );
    }
}
