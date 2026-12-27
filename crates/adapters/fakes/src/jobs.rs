use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_domain::{
    Job, JobId, JobKind, JobState, MOST_WAITING_JOBS, Prebuild, ProjectId, RevisionId, ServerId, Timestamp,
};
use weft_ports::{JobQueue, JobQueueError, UNTOLD_AFTER};

use crate::lock;

/// Jobs in memory, oldest first. Every call runs under one lock, as one transaction would.
#[derive(Debug, Default)]
pub struct MemoryJobs(
    Mutex<Vec<Job>>,
    /// The builds whose deployment is not known to have ended with them, since when each may be handed out as untold.
    Mutex<BTreeMap<JobId, Timestamp>>,
    /// Whether no job can be claimed (`fail_claims`).
    AtomicBool,
);

impl MemoryJobs {
    /// Makes every later `claim` fail (`true`), or work again (`false`).
    pub fn fail_claims(&self, failing: bool) {
        self.2.store(failing, Ordering::SeqCst);
    }

    /// `job` as it just ended, its deployment still to be ended with it when it has one.
    fn ended(&self, job: &Job, now: Timestamp) {
        if job.kind.is_deploy() {
            lock(&self.1).insert(job.id.clone(), now);
        }
    }

    /// Whether `expire` or `untold` would hand out a job at `now`.
    pub fn to_carry_on(&self, now: Timestamp) -> bool {
        lock(&self.0).iter().any(|job| job.lease.ran_out(now))
            || lock(&self.1).values().any(|since| now.since(*since) >= UNTOLD_AFTER)
    }
}

fn pending(job: &&Job) -> bool {
    matches!(job.lease.state, JobState::Queued | JobState::Leased { .. })
}

/// What is asked for in `project` and not ended.
fn asked_for(jobs: &[Job], project: &ProjectId) -> usize {
    jobs.iter().filter(pending).filter(|j| j.kind.is_asked_for() && j.kind.app().0 == project).count()
}

/// The job that stands for `work`: the one with its key, or else one not ended that it may not be queued beside.
fn standing_for<'a>(jobs: &'a [Job], work: &JobKind) -> Option<&'a Job> {
    let (key, one_at_a_time) = (work.idempotency_key(), work.pending_key());
    let busy = |j: &&Job| one_at_a_time.is_some() && j.kind.pending_key() == one_at_a_time;
    let same = jobs.iter().find(|j| j.kind.idempotency_key() == key);
    same.or_else(|| jobs.iter().filter(pending).find(busy))
}

impl JobQueue for MemoryJobs {
    async fn enqueue(&self, job: Job) -> Result<Job, JobQueueError> {
        let mut jobs = lock(&self.0);
        if let Some(existing) = standing_for(&jobs, &job.kind) {
            return Ok(existing.clone());
        }
        if job.kind.is_asked_for() && asked_for(&jobs, job.kind.app().0) >= MOST_WAITING_JOBS {
            return Err(JobQueueError::Full(MOST_WAITING_JOBS));
        }
        jobs.push(job.clone());
        Ok(job)
    }

    async fn there_already(&self, work: &[&JobKind]) -> Result<BTreeMap<String, Job>, JobQueueError> {
        let jobs = lock(&self.0);
        let there = |kind: &&JobKind| Some((kind.idempotency_key(), standing_for(&jobs, kind)?.clone()));
        Ok(work.iter().filter_map(there).collect())
    }

    async fn claim(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        now: Timestamp,
        lease: Duration,
        eligible: &(dyn Fn(&Job) -> bool + Sync),
    ) -> Result<Option<Job>, JobQueueError> {
        if self.2.load(Ordering::SeqCst) {
            return Err(JobQueueError::Unavailable("no job can be claimed".to_owned()));
        }
        let mut jobs = lock(&self.0);
        let mine = |j: &&Job| projects.contains(j.kind.app().0) && j.lease.claimable(now) && eligible(j);
        let given = |j: &&Job| {
            let key = j.kind.beside();
            let beside = key.and_then(|key| jobs.iter().find(|other| other.kind.idempotency_key() == key));
            j.may_be_handed_out(beside, now)
        };
        let id = jobs.iter().filter(mine).find(given).map(|j| j.id.clone());
        let Some(job) = jobs.iter_mut().find(|j| Some(&j.id) == id.as_ref()) else {
            return Ok(None);
        };
        job.lease.claim(server, now, lease)?;
        Ok(Some(job.clone()))
    }

    async fn close(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Option<Job>, JobQueueError> {
        let mut jobs = lock(&self.0);
        let Some(job) = jobs.iter_mut().find(|j| &j.id == id && j.lease.claimable(now)) else {
            return Ok(None);
        };
        job.lease.close(server, now, outcome)?;
        self.ended(job, now);
        Ok(Some(job.clone()))
    }

    async fn prebuilds(
        &self,
        projects: &[ProjectId],
        revisions: &[RevisionId],
        now: Timestamp,
    ) -> Result<BTreeMap<RevisionId, Prebuild>, JobQueueError> {
        let asked = |j: &&Job| {
            let (project, revision) = (j.kind.app().0, j.kind.revision());
            j.kind.is_ahead() && projects.contains(project) && revisions.contains(revision)
        };
        let found = |j: &Job| (j.kind.revision().clone(), Prebuild::of(j, now));
        Ok(lock(&self.0).iter().filter(asked).map(found).collect())
    }

    async fn waiting(&self, projects: &[ProjectId], now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let mine = |j: &&Job| projects.contains(j.kind.app().0) && j.lease.claimable(now);
        Ok(lock(&self.0).iter().filter(mine).cloned().collect())
    }

    async fn leased(&self, projects: &[ProjectId], now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let mine = |j: &&Job| projects.contains(j.kind.app().0) && j.lease.holder(now).is_some();
        Ok(lock(&self.0).iter().filter(mine).cloned().collect())
    }

    async fn unended(&self, projects: &[ProjectId]) -> Result<Vec<Job>, JobQueueError> {
        let (jobs, untold) = (lock(&self.0), lock(&self.1));
        let mine = |j: &&Job| projects.contains(j.kind.app().0) && j.kind.is_deploy();
        Ok(jobs.iter().filter(mine).filter(|j| pending(j) || untold.contains_key(&j.id)).cloned().collect())
    }

    async fn open(&self, project: &ProjectId) -> Result<usize, JobQueueError> {
        Ok(asked_for(&lock(&self.0), project))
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
        self.ended(job, now);
        Ok(job.clone())
    }

    async fn expire(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let mut jobs = lock(&self.0);
        let expired: Vec<Job> =
            jobs.iter_mut().filter_map(|job| job.lease.expire(now).then(|| job.clone())).collect();
        expired.iter().for_each(|job| self.ended(job, now));
        Ok(expired)
    }

    async fn untold(&self, now: Timestamp) -> Result<Vec<Job>, JobQueueError> {
        let jobs = lock(&self.0);
        let mut untold = lock(&self.1);
        let mut handed = Vec::new();
        for job in jobs.iter() {
            if handed.len() == 100 {
                break;
            }
            if let Some(since) = untold.get_mut(&job.id).filter(|since| now.since(**since) >= UNTOLD_AFTER) {
                *since = now;
                handed.push(job.clone());
            }
        }
        Ok(handed)
    }

    async fn is_told(&self, id: &JobId) -> Result<bool, JobQueueError> {
        Ok(!lock(&self.1).contains_key(id))
    }

    async fn told(&self, id: &JobId) -> Result<(), JobQueueError> {
        lock(&self.1).remove(id);
        Ok(())
    }

    async fn build_again(&self, id: &JobId, now: Timestamp) -> Result<Job, JobQueueError> {
        let mut jobs = lock(&self.0);
        let job =
            jobs.iter_mut().find(|j| &j.id == id).ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
        job.lease.again()?;
        lock(&self.1).remove(id);
        if !pending(&&*job) {
            self.ended(job, now);
        }
        Ok(job.clone())
    }

    async fn get(&self, id: &JobId) -> Result<Option<Job>, JobQueueError> {
        Ok(lock(&self.0).iter().find(|j| &j.id == id).cloned())
    }
}

impl MemoryJobs {
    /// Forgets the project's builds and runs, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        let mut jobs = crate::lock(&self.0);
        jobs.retain(|job| match &job.kind {
            weft_domain::JobKind::Build { project: of, .. }
            | weft_domain::JobKind::Run { project: of, .. } => of != project,
        });
        lock(&self.1).retain(|id, _| jobs.iter().any(|job| &job.id == id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::job_queue_contract!((MemoryJobs::default(), ()));
}
