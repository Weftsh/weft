use std::sync::Mutex;
use std::time::Duration;

use weft_domain::{Job, JobId, JobState, ServerId, Timestamp};
use weft_ports::{JobQueue, JobQueueError};

use crate::lock;

/// Jobs in memory, oldest first. Every call runs under one lock, as one transaction would.
#[derive(Debug, Default)]
pub struct MemoryJobs(Mutex<Vec<Job>>);

impl JobQueue for MemoryJobs {
    async fn enqueue(&self, job: Job) -> Result<Job, JobQueueError> {
        let mut jobs = lock(&self.0);
        let key = job.kind.idempotency_key();
        if let Some(existing) = jobs.iter().find(|j| j.kind.idempotency_key() == key) {
            return Ok(existing.clone());
        }
        let pending = |j: &&Job| matches!(j.lease.state, JobState::Queued | JobState::Leased { .. });
        let one_at_a_time = job.kind.pending_key();
        let busy = jobs
            .iter()
            .filter(pending)
            .find(|j| one_at_a_time.is_some() && j.kind.pending_key() == one_at_a_time);
        if let Some(existing) = busy {
            return Ok(existing.clone());
        }
        jobs.push(job.clone());
        Ok(job)
    }

    async fn claim(
        &self,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> Result<Option<Job>, JobQueueError> {
        let mut jobs = lock(&self.0);
        let Some(job) = jobs.iter_mut().find(|j| j.lease.claimable(now) && eligible(j)) else {
            return Ok(None);
        };
        job.lease.claim(server, now, lease)?;
        Ok(Some(job.clone()))
    }

    async fn waiting(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        Ok(lock(&self.0).iter().filter(|j| j.lease.claimable(now)).cloned().collect())
    }

    async fn renew(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        lease: Duration,
    ) -> Result<(), JobQueueError> {
        let mut jobs = lock(&self.0);
        let job =
            jobs.iter_mut().find(|j| &j.id == id).ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
        Ok(job.lease.renew(server, now, lease)?)
    }

    async fn finish(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Job, JobQueueError> {
        let mut jobs = lock(&self.0);
        let job =
            jobs.iter_mut().find(|j| &j.id == id).ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
        job.lease.finish(server, now, outcome)?;
        Ok(job.clone())
    }

    async fn expire(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        Ok(lock(&self.0).iter_mut().filter_map(|job| job.lease.expire(now).then(|| job.clone())).collect())
    }

    async fn get(&self, id: &JobId) -> Result<Option<Job>, JobQueueError> {
        Ok(lock(&self.0).iter().find(|j| &j.id == id).cloned())
    }
}

impl MemoryJobs {
    /// Forgets the project's builds and runs, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        crate::lock(&self.0).retain(|job| match &job.kind {
            weft_domain::JobKind::Build { project: of, .. }
            | weft_domain::JobKind::Run { project: of, .. } => of != project,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::job_queue_contract!((MemoryJobs::default(), ()));
}
