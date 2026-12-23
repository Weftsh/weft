//! Prebuilds (decision 0094, `specs/tla/BuildServers.tla`): a deploy built ahead on one of the team's build servers
//! and kept in its bucket, for the server its app is placed on to take. The deploy's own job stays where it was,
//! claimed only by the app's server and ending the deployment; its prebuild is queued beside it, once, as the app's
//! server asks, or as an idle server does while the app's is at work (`helping`), and claimed only by a server that
//! builds for others while the deploy's job waits. The deploy's job waits while a server holds its prebuild. The job of
//! an app whose server does not carry `build` also waits for one that is queued, unless no build server is online. No
//! deploy is built ahead while an older one of its app is still building.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{
    BuildEnd, Job, JobId, JobState, Lease, Prebuild, ProjectId, Revision, RevisionId, RevisionStatus,
    STOPPED_RESPONDING, ServerId, ServerLabel, ServerRecord, Timestamp, builds_for_others, hands_builds_over,
    may_build_for, prebuild_failed,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::placing::app_of;

/// Why a prebuild nobody needs any more is closed without being built.
const NOT_NEEDED: &str = "its app's server took the deploy's job first: nothing was built ahead";

/// Whether a prebuild that ended for `reason` left its deploy to the app's server to build: nobody built it, or its
/// builders went quiet and the app's server `carries` the label `build`, so that it builds its own.
fn left_to_the_apps_server(reason: &str, carries: bool) -> bool {
    reason == NOT_NEEDED || (carries && reason == STOPPED_RESPONDING)
}

/// The projects of `jobs`, each once.
fn projects_of(jobs: &[&Job]) -> Vec<ProjectId> {
    let projects: BTreeSet<ProjectId> = jobs.iter().map(|job| job.kind.app().0.clone()).collect();
    projects.into_iter().collect()
}

/// Whether `server` carries `build`, by its team's `records`. One that is not on record carries every label.
pub(crate) fn carries_build(server: &ServerId, records: &[ServerRecord]) -> bool {
    let on_record = records.iter().find(|record| &record.id == server);
    on_record.is_none_or(|record| record.labels.contains(&ServerLabel::build()))
}

/// What the server asking for work makes of the prebuilds of the team's deploys, as it asks.
#[derive(Debug, Default)]
pub(crate) struct Ahead {
    /// The deploys' jobs of apps on the asking server that wait for their prebuild.
    pub(crate) held: BTreeSet<JobId>,
    /// The deploys' jobs whose prebuild failed, with why: the asking server closes them, failing the deployment.
    pub(crate) failed: BTreeMap<JobId, String>,
    /// The deploys' jobs whose prebuild succeeded.
    pub(crate) built: BTreeSet<JobId>,
    /// The revisions whose deploy's job waits: only their prebuilds are built.
    pub(crate) waiting: BTreeSet<RevisionId>,
    /// Those of `waiting` whose queued prebuild the asking server may take before anything else: it builds for the
    /// server their app runs on, which does not carry `build`.
    pub(crate) builds: BTreeSet<RevisionId>,
    /// The revisions whose turn it is to be built ahead (`turns`), as it asked.
    pub(crate) first: BTreeSet<RevisionId>,
    /// Whether the asking server hands its builds over: it builds a deploy only when nobody else can.
    pub(crate) hands_over: bool,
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
        let mut first = BTreeSet::new();
        // Without a bucket nothing is built ahead, but for what was queued while there was one.
        if bucket || waiting.iter().any(|job| job.kind.is_ahead()) {
            let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
            first = self.turns(&deploys).await?;
        }
        let builds = self.builds_ahead(server, records, waiting, &deploys, &first).await?;
        let mut ahead = Ahead { waiting: deploys, builds, first, ..Ahead::default() };
        for stale in
            waiting.iter().filter(|job| job.kind.is_ahead() && !ahead.waiting.contains(job.kind.revision()))
        {
            self.close(server, stale, Err(NOT_NEEDED.to_owned())).await?;
        }
        self.hand_over(server, records, bucket, mine, &mut ahead).await?;
        Ok(ahead)
    }

    /// Says in `ahead` what became of the prebuild of each of `deploys`, whose apps are on `server`. If `server` hands its
    /// builds over, it queues first the one of the app's oldest deploy, once.
    pub(crate) async fn hand_over(
        &self,
        server: &ServerId,
        records: &[ServerRecord],
        bucket: bool,
        deploys: &[&Job],
        ahead: &mut Ahead,
    ) -> Result<(), BuildError> {
        let hands_over = hands_builds_over(server, records, bucket, self.clock.now());
        ahead.hands_over = hands_over;
        let carries = carries_build(server, records);
        let mut prebuilds = self.prebuilds_of(deploys).await?;
        for deploy in deploys {
            let first = ahead.first.contains(deploy.kind.revision());
            let prebuild = match prebuilds.remove(deploy.kind.revision()) {
                None if hands_over && first => {
                    let (prebuild, new) = self.queue_ahead(deploy).await?;
                    ahead.queued |= new;
                    Prebuild::of(&prebuild, self.clock.now())
                }
                // An older one comes first, and it ends: the queue holds its build. Then this one is handed over too.
                None | Some(Prebuild::Queued) if hands_over && !first => {
                    ahead.held.insert(deploy.id.clone());
                    continue;
                }
                None => continue,
                Some(prebuild) => prebuild,
            };
            match prebuild {
                Prebuild::Queued if !hands_over => {}
                Prebuild::Queued | Prebuild::Held(_) => {
                    ahead.held.insert(deploy.id.clone());
                }
                Prebuild::Done => {
                    ahead.built.insert(deploy.id.clone());
                }
                Prebuild::Failed(reason) if left_to_the_apps_server(&reason, carries) => {}
                Prebuild::Failed(reason) => {
                    ahead.failed.insert(deploy.id.clone(), prebuild_failed(&reason));
                }
            }
        }
        Ok(())
    }

    /// What became of the prebuilds of `deploys`, by revision: one that has none is not among them.
    pub(crate) async fn prebuilds_of(
        &self,
        deploys: &[&Job],
    ) -> Result<BTreeMap<RevisionId, Prebuild>, BuildError> {
        if deploys.is_empty() {
            return Ok(BTreeMap::new());
        }
        let projects = projects_of(deploys);
        let revisions: Vec<RevisionId> = deploys.iter().map(|job| job.kind.revision().clone()).collect();
        Ok(self.jobs.prebuilds(&projects, &revisions, self.clock.now()).await?)
    }

    /// Queues the prebuild of `deploy` unless it has one, and says which it has and whether it is new.
    pub(crate) async fn queue_ahead(&self, deploy: &Job) -> Result<(Job, bool), BuildError> {
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = deploy.kind.ahead().ok_or_else(|| JobQueueError::UnknownJob(deploy.id.clone()))?;
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        let prebuild = crate::traced_jobs::Traced(self.jobs)
            .enqueue(Job { id: id.clone(), kind, lease, created_at: self.clock.now() })
            .await?;
        let new = prebuild.id == id;
        Ok((prebuild, new))
    }

    /// The revisions whose turn it is to be built ahead, one for each app of `deploys` at most: its oldest deploy that is
    /// building and that the queue still holds, so that two deploys of one app are never built at once, nor their
    /// `release:` commands run. One left `building` with no build in the queue is ended by nothing, and has no turn.
    pub(crate) async fn turns(&self, deploys: &[&Job]) -> Result<BTreeSet<RevisionId>, BuildError> {
        if deploys.is_empty() {
            return Ok(BTreeSet::new());
        }
        let projects = projects_of(deploys);
        let unended = self.jobs.unended(&projects).await?;
        let named = unended.iter().map(|job| job.kind.revision().clone()).collect();
        let building = self.deployments.building(&projects, &named).await.map_err(DeployError::from)?;
        let mut apps = BTreeSet::new();
        let first = |job: &&Job| building.contains(job.kind.revision()) && apps.insert(app_of(job));
        Ok(unended.iter().filter(first).map(|job| job.kind.revision().clone()).collect())
    }

    /// The revisions among `deploys` whose prebuild waits and `server` may build: for the server their app runs on, as
    /// that server asks whether to wait for it (`may_build_for`). An app whose server carries `build` comes after all else
    /// (`helping`).
    async fn builds_ahead(
        &self,
        server: &ServerId,
        records: &[ServerRecord],
        waiting: &[Job],
        deploys: &BTreeSet<RevisionId>,
        first: &BTreeSet<RevisionId>,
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
            let may = on.is_some_and(|on| {
                !on.labels.contains(&ServerLabel::build()) && may_build_for(asking, on, now)
            });
            if may && first.contains(prebuild.kind.revision()) {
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
    /// is ready only once it has the build. One whose builders went quiet is left to an app's server that carries `build`.
    /// Once the app's server took its job, the prebuild changes nothing.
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
            (JobState::Failed { reason }, _)
                if waits && reason == STOPPED_RESPONDING && self.builds_its_own(job).await? =>
            {
                None
            }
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

    /// Whether the server that `job`'s app runs on carries `build`, and so builds what nobody built ahead for it.
    async fn builds_its_own(&self, job: &Job) -> Result<bool, BuildError> {
        let (moving, placements) = (self.servers.moving().await?, self.servers.placements().await?);
        let Some(on) = self.server_of(&app_of(job), &placements, &moving).await? else { return Ok(true) };
        let Some(team) = self.servers.team_of(&on).await? else { return Ok(true) };
        Ok(carries_build(&on, &self.servers.list(&team).await?))
    }
}

#[cfg(test)]
#[path = "prebuilds_tests.rs"]
mod tests;
