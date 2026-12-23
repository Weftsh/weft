//! Prebuilds (decision 0094, `specs/tla/BuildServers.tla`): a deploy built ahead on one of the team's build servers
//! and kept in its bucket, for the server its app is placed on to take. The deploy's own job stays where it was,
//! claimed only by the app's server and ending the deployment; its prebuild is queued beside it, once, as the app's
//! server asks, and claimed only by a build server while the deploy's job waits. The deploy's job waits while its
//! prebuild is queued or running, unless no build server is online.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{
    BuildEnd, Job, JobId, JobState, Lease, Revision, RevisionId, RevisionStatus, ServerId, ServerRecord,
    Timestamp, builds_for_others, hands_builds_over, may_build_for, prebuild_failed,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::placing::app_of;

/// Why a prebuild nobody needs any more is closed without being built.
const NOT_NEEDED: &str = "its app's server took the deploy's job first: nothing was built ahead";

/// What the server asking for work makes of the prebuilds of the team's deploys, as it asks.
#[derive(Debug, Default)]
pub(crate) struct Ahead {
    /// The deploys' jobs of apps on the asking server that wait while their prebuild is queued or running.
    pub(crate) held: BTreeSet<JobId>,
    /// The deploys' jobs whose prebuild failed, with why: the asking server closes them, failing the deployment.
    pub(crate) failed: BTreeMap<JobId, String>,
    /// The deploys' jobs whose prebuild succeeded.
    pub(crate) built: BTreeSet<JobId>,
    /// The revisions whose deploy's job waits: only their prebuilds are built.
    pub(crate) waiting: BTreeSet<RevisionId>,
    /// Those of `waiting` whose prebuild the asking server may take: it builds for the server their app runs on.
    pub(crate) builds: BTreeSet<RevisionId>,
    /// Whether a prebuild was queued just now, which a build server's held claim should hear of.
    pub(crate) queued: bool,
}

impl Ahead {
    /// Whether the asking server may take `job` as far as prebuilds go: a prebuild only if it builds for the
    /// app's server and the deploy's job still waits; a deploy's job unless it waits for its prebuild.
    pub(crate) fn allows(&self, job: &Job) -> bool {
        if job.kind.is_ahead() {
            self.builds.contains(job.kind.revision())
        } else {
            !self.held.contains(&job.id)
        }
    }
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// The prebuilds of the deploys among `waiting` whose apps are on `server` (`mine`), each queued once if
    /// `server` hands its builds over (decision 0094); and the prebuilds no deploy waits for any more, closed.
    pub(crate) async fn ahead(
        &self,
        server: &ServerId,
        records: &[ServerRecord],
        bucket: bool,
        waiting: &[Job],
        mine: &[&Job],
    ) -> Result<Ahead, BuildError> {
        let deploys: BTreeSet<RevisionId> = waiting
            .iter()
            .filter(|job| job.kind.is_deploy())
            .map(|job| job.kind.revision().clone())
            .collect();
        let builds = self.builds_ahead(server, records, waiting, &deploys).await?;
        let mut ahead = Ahead { waiting: deploys, builds, ..Ahead::default() };
        for stale in
            waiting.iter().filter(|job| job.kind.is_ahead() && !ahead.waiting.contains(job.kind.revision()))
        {
            self.close(server, stale, Err(NOT_NEEDED.to_owned())).await?;
        }
        self.hand_over(server, records, bucket, mine, &mut ahead).await?;
        Ok(ahead)
    }

    /// Queues the prebuild of each of `deploys`, whose apps are on `server`, once, if `server` hands its builds over, and
    /// says in `ahead` what became of each.
    pub(crate) async fn hand_over(
        &self,
        server: &ServerId,
        records: &[ServerRecord],
        bucket: bool,
        deploys: &[&Job],
        ahead: &mut Ahead,
    ) -> Result<(), BuildError> {
        let now = self.clock.now();
        if !hands_builds_over(server, records, bucket, now) {
            return Ok(());
        }
        for deploy in deploys {
            let Some(kind) = deploy.kind.ahead() else { continue };
            let id =
                JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
            let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
            let prebuild = crate::traced_jobs::Traced(self.jobs)
                .enqueue(Job { id: id.clone(), kind, lease, created_at: now })
                .await?;
            ahead.queued |= prebuild.id == id;
            match prebuild.lease.state {
                JobState::Succeeded => {
                    ahead.built.insert(deploy.id.clone());
                }
                JobState::Failed { reason } => {
                    ahead.failed.insert(deploy.id.clone(), prebuild_failed(&reason));
                }
                JobState::Queued | JobState::Leased { .. } => {
                    ahead.held.insert(deploy.id.clone());
                }
            }
        }
        Ok(())
    }

    /// The revisions among `deploys` whose prebuild waits and `server` may build: for the server their app runs on, as
    /// that server asks whether to wait for it (`may_build_for`).
    async fn builds_ahead(
        &self,
        server: &ServerId,
        records: &[ServerRecord],
        waiting: &[Job],
        deploys: &BTreeSet<RevisionId>,
    ) -> Result<BTreeSet<RevisionId>, BuildError> {
        let now = self.clock.now();
        let mut builds = BTreeSet::new();
        let asking = records.iter().find(|r| &r.id == server && builds_for_others(r, now));
        let prebuilds: Vec<&Job> = waiting
            .iter()
            .filter(|job| job.kind.is_ahead() && deploys.contains(job.kind.revision()))
            .collect();
        let Some(asking) = asking.filter(|_| !prebuilds.is_empty()) else { return Ok(builds) };
        let moving = self.servers.moving().await?;
        let placements = self.servers.placements().await?;
        for prebuild in prebuilds {
            let on = self.server_of(&app_of(prebuild), &placements, &moving).await?;
            let on = on.and_then(|on| records.iter().find(|r| r.id == on));
            if on.is_some_and(|on| may_build_for(asking, on, now)) {
                builds.insert(prebuild.kind.revision().clone());
            }
        }
        Ok(builds)
    }

    /// What a job just claimed by `server` comes to: itself to hand out, or nothing when it was closed with no work: a
    /// prebuild nobody needs, a deploy whose prebuild failed (which fails its deployment with why), or a deploy whose
    /// deployment ended already (its prebuild skipped it). A deployment it fails joins `ended`.
    pub(crate) async fn settle(
        &self,
        server: &ServerId,
        job: Job,
        ahead: &Ahead,
        ended: &mut crate::Ended,
    ) -> Result<Option<Job>, BuildError> {
        if job.kind.is_ahead() && !ahead.waiting.contains(job.kind.revision()) {
            self.close(server, &job, Err(NOT_NEEDED.to_owned())).await?;
            return Ok(None);
        }
        if !job.kind.is_deploy() {
            return Ok(Some(job));
        }
        if let Some(why) = ahead.failed.get(&job.id) {
            let failed = BuildEnd::Failed(why.clone());
            let revision = self.report(&job.id, server, failed, Vec::new(), None, None).await?;
            ended.add(&job, revision);
            return Ok(None);
        }
        let (project, revision) = (job.kind.app().0, job.kind.revision());
        if self.deployments().find(project, revision).await?.status != RevisionStatus::Building {
            // One kept ready meanwhile, its build queued again as its report seemed lost, may not be live yet.
            if let Some(closed) = self.close(server, &job, Ok(())).await? {
                self.carry_on(&closed, ended).await;
            }
            return Ok(None);
        }
        Ok(Some(job))
    }

    /// Ends a job `server` holds, or that waits, with no work done, changing no deployment, and returns it as it ended:
    /// none if another took it since.
    async fn close(
        &self,
        server: &ServerId,
        job: &Job,
        outcome: Result<(), String>,
    ) -> Result<Option<Job>, BuildError> {
        let now = self.clock.now();
        let held = match &job.lease.state {
            JobState::Leased { server: holder, until } => holder == server && now < *until,
            _ => false,
        };
        let queue = crate::traced_jobs::Traced(self.jobs);
        if held {
            return Ok(Some(queue.finish(&job.id, server, now, outcome).await?));
        }
        Ok(queue.close(&job.id, server, now, outcome).await?)
    }

    /// Ends a prebuild's deployment as the prebuild ended, while the deploy's job still waits: failed or skipped
    /// then and there, with the build server's words; a prebuild that succeeded leaves it to the app's server, which
    /// is ready only once it has the build. Once the app's server took its job, the prebuild changes nothing.
    pub(crate) async fn apply_ahead(
        &self,
        job: &Job,
        skipped: Option<String>,
        warnings: Vec<String>,
        built: Option<String>,
        now: Timestamp,
    ) -> Result<Revision, BuildError> {
        let (project, revision) = (job.kind.app().0, job.kind.revision());
        let waiting = self.jobs.waiting(std::slice::from_ref(project), now).await?;
        let waits = waiting.iter().any(|j| j.kind.is_deploy() && j.kind.revision() == revision);
        let end = match (&job.lease.state, skipped) {
            (JobState::Failed { reason }, _) => Some(BuildEnd::Failed(prebuild_failed(reason))),
            (JobState::Succeeded, Some(why)) => Some(BuildEnd::Skipped(why)),
            _ => None,
        };
        let deployments = self.deployments();
        match end {
            Some(end) if waits => {
                Ok(deployments.finish(project, revision, end, warnings, built, None).await?)
            }
            _ => Ok(deployments.find(project, revision).await?),
        }
    }
}

#[cfg(test)]
#[path = "prebuilds_tests.rs"]
mod tests;
