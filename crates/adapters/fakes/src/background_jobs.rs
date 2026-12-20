use std::sync::Mutex;

use weft_domain::{BackgroundJob, BackgroundJobId, DeliveryState, Outcome, ProjectId, ServerId, Timestamp};
use weft_ports::{BackgroundJobError, BackgroundJobStore};

use crate::lock;

/// Background jobs in memory, in the order they were queued, behind one lock.
#[derive(Debug, Default)]
pub struct MemoryBackgroundJobs {
    jobs: Mutex<Vec<BackgroundJob>>,
}

fn open(job: &BackgroundJob) -> bool {
    matches!(job.delivery.state, DeliveryState::Waiting { .. } | DeliveryState::Delivering { .. })
}

impl BackgroundJobStore for MemoryBackgroundJobs {
    async fn enqueue(&self, job: BackgroundJob, most: u64) -> Result<BackgroundJob, BackgroundJobError> {
        let mut jobs = lock(&self.jobs);
        let waiting = jobs.iter().filter(|kept| kept.project == job.project && open(kept)).count();
        let waiting = u64::try_from(waiting).unwrap_or(u64::MAX);
        if waiting >= most {
            return Err(BackgroundJobError::Full(waiting));
        }
        jobs.push(job.clone());
        Ok(job)
    }

    async fn claim(
        &self,
        projects: &[ProjectId],
        server: &ServerId,
        now: Timestamp,
        most: usize,
    ) -> Result<Vec<BackgroundJob>, BackgroundJobError> {
        let mut jobs = lock(&self.jobs);
        let mut theirs: Vec<&mut BackgroundJob> =
            jobs.iter_mut().filter(|job| projects.contains(&job.project)).collect();
        for job in &mut theirs {
            job.delivery.lapse(now);
        }
        let mut due: Vec<&mut BackgroundJob> =
            theirs.into_iter().filter(|job| job.delivery.claimable(now)).collect();
        due.sort_by_key(|job| match job.delivery.state {
            DeliveryState::Waiting { due } => due,
            _ => now,
        });
        let mut claimed = Vec::new();
        for job in due.into_iter().take(most) {
            if job.delivery.claim(server, now).is_ok() {
                claimed.push(job.clone());
            }
        }
        Ok(claimed)
    }

    async fn report(
        &self,
        id: &BackgroundJobId,
        server: &ServerId,
        attempt: u32,
        outcome: Outcome,
        now: Timestamp,
    ) -> Result<BackgroundJob, BackgroundJobError> {
        let mut jobs = lock(&self.jobs);
        let job = jobs
            .iter_mut()
            .find(|job| &job.id == id)
            .ok_or_else(|| BackgroundJobError::Unknown(id.clone()))?;
        job.delivery.report(server, attempt, outcome, now).map_err(|_| BackgroundJobError::NotHeld)?;
        Ok(job.clone())
    }

    async fn next_due(&self, projects: &[ProjectId]) -> Result<Option<Timestamp>, BackgroundJobError> {
        let jobs = lock(&self.jobs);
        let times = jobs.iter().filter(|job| projects.contains(&job.project)).filter_map(|job| {
            match job.delivery.state {
                DeliveryState::Waiting { due } => Some(due),
                DeliveryState::Delivering { until, .. } => Some(until),
                DeliveryState::Done { .. } | DeliveryState::Dead { .. } => None,
            }
        });
        Ok(times.min())
    }

    async fn list(&self, project: &ProjectId, most: usize) -> Result<Vec<BackgroundJob>, BackgroundJobError> {
        let jobs = lock(&self.jobs);
        Ok(jobs.iter().rev().filter(|job| &job.project == project).take(most).cloned().collect())
    }

    async fn prune(&self, now: Timestamp) -> Result<u64, BackgroundJobError> {
        let mut jobs = lock(&self.jobs);
        let before = jobs.len();
        jobs.retain(|job| job.delivery.kept_until().is_none_or(|until| until > now));
        Ok(u64::try_from(before.saturating_sub(jobs.len())).unwrap_or(u64::MAX))
    }
}

impl MemoryBackgroundJobs {
    /// Forgets the project's background jobs, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.jobs).retain(|job| &job.project != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::background_job_store_contract!((MemoryBackgroundJobs::default(), ()));
}
