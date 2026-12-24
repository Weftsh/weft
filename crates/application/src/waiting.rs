//! What each deploy that nobody has begun to build waits behind: the job its server is at work on, and the builds before
//! it. Everything is read once, however many deploys wait, and `WhereTo::behind` works on what was read. The words are `weft_domain::placement::Behind`'s.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::placement::{Behind, WorksOn};
use weft_domain::{
    EnvTarget, Job, JobState, Move, NoPlacement, Prebuild, ProjectId, Revision, RevisionId, ServerId,
    ServerRecord, TeamId, Timestamp, may_build_for_busy, routed_as,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore, Standing};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::placing::{App, AtWork, Placing, WhereTo, app_of, booked_away};

/// A team's jobs, as they were read at `now`, and what became of what they are for.
#[derive(Debug)]
pub struct Queue {
    /// Those that wait, the oldest first.
    pub waiting: Vec<Job>,
    /// Those under a live lease. Read apart from those that wait, they are read after them: one handed out in between is
    /// then among both, and is being built.
    pub leased: Vec<Job>,
    /// What became of the prebuilds of the deploys that wait. One that has none is not among them.
    pub prebuilds: BTreeMap<RevisionId, Prebuild>,
    /// The deployments of the deploys that wait which have not ended.
    pub building: BTreeSet<RevisionId>,
    /// The apps a booked move takes elsewhere of which nothing is routed.
    pub unrouted: BTreeSet<App>,
    pub now: Timestamp,
}

/// The apps of the booked ones of `moving` of which nothing is routed (`Queue::unrouted`), by where their projects stand
/// and the `ready` deployments their branches' names may reach (`DeploymentStore::routed`).
pub fn unrouted(moving: &[Move], stands: &[Standing], ready: &[Revision]) -> BTreeSet<App> {
    let nothing_routed = |moved: &&Move| {
        let own: Vec<Revision> = ready.iter().filter(|r| r.project == moved.project).cloned().collect();
        let serves = |stands: &Standing| stands.project == moved.project && stands.production.is_some();
        let live = moved.environment == EnvTarget::Production && stands.iter().any(serves);
        !live && routed_as(moved.environment, None, &own).is_empty()
    };
    let booked = moving.iter().filter(|moved| moved.phase.holds_room());
    booked.filter(nothing_routed).map(|moved| (moved.project.clone(), moved.environment)).collect()
}

impl Queue {
    /// The deploys' own jobs that wait.
    fn deploys(&self) -> impl Iterator<Item = &Job> {
        self.waiting.iter().filter(|job| job.kind.is_deploy())
    }

    /// The jobs of those of `deploys` that no server has.
    fn of(&self, deploys: &[&Revision]) -> Vec<&Job> {
        deploys.iter().filter_map(|deploy| self.waiting_for(&deploy.id)).collect()
    }

    /// Whether `job` waits though its deployment has ended, as one does whose prebuild failed: its server closes it with
    /// no work done, so nothing waits behind it.
    fn is_over(&self, job: &Job) -> bool {
        job.kind.is_deploy() && !self.building.contains(job.kind.revision())
    }

    /// `revision`'s own job, while no server has it.
    fn waiting_for(&self, revision: &RevisionId) -> Option<&Job> {
        let own = |job: &&Job| job.kind.is_deploy() && job.kind.revision() == revision;
        self.waiting.iter().find(own).filter(|job| !self.is_leased(job))
    }

    fn is_leased(&self, job: &Job) -> bool {
        self.leased.iter().any(|leased| leased.id == job.id)
    }

    /// The job `server` is at work on. One started again may hold the lease it left behind too, which ends first.
    fn held_by(&self, server: &ServerId) -> Option<&Job> {
        let until = |job: &&Job| match job.lease.state {
            JobState::Leased { until, .. } => until,
            _ => self.now,
        };
        self.leased.iter().filter(|job| job.lease.holder(self.now) == Some(server)).max_by_key(until)
    }

    /// Whether `other` builds an older deploy of the app `deploy` builds: ahead or not, as old as that deploy is.
    fn is_earlier(&self, other: &Job, deploy: &Job) -> bool {
        let own = |job: &&Job| job.kind.is_deploy() && job.kind.revision() == other.kind.revision();
        let queued = self.waiting.iter().chain(&self.leased).find(own).unwrap_or(other);
        (other.kind.is_deploy() || other.kind.is_ahead())
            && app_of(other) == app_of(deploy)
            && queued.id != deploy.id
            && queued.created_at <= deploy.created_at
    }

    /// The builds that wait and were queued before `deploy`: deploys and rebuilds, the oldest first.
    fn before<'a>(&'a self, deploy: &'a Job) -> impl Iterator<Item = &'a Job> {
        let older = self.waiting.iter().take_while(|job| job.id != deploy.id);
        older.filter(|job| !job.kind.is_run() && !job.kind.is_ahead() && !self.is_leased(job))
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
    /// Where `team`'s deploys go now, `ours` being all of its projects.
    pub async fn where_to(&self, team: &TeamId, ours: &[ProjectId]) -> Result<WhereTo, BuildError> {
        Ok(Placing { servers: self.servers, clock: self.clock }.where_to(team, ours).await?)
    }

    /// The server `app`'s next build goes to, or why it waits, for the list and for a dry run alike: where it is placed or
    /// moves to, or where placement would put it now.
    pub(crate) async fn server_now(
        &self,
        to: &WhereTo,
        app: &App,
        at_work: &AtWork,
    ) -> Result<Result<ServerId, NoPlacement>, BuildError> {
        let on = self.server_of(app, &to.placements, &to.moving).await?;
        Ok(on.map_or_else(|| to.server_for(app, at_work), Ok))
    }

    /// `WhereTo::behind`, among the jobs of `ours`, the team's projects.
    pub async fn behind(
        &self,
        to: &WhereTo,
        ours: &[ProjectId],
        deploys: &[&Revision],
    ) -> Result<BTreeMap<RevisionId, Behind>, BuildError> {
        if deploys.is_empty() {
            return Ok(BTreeMap::new());
        }
        let now = self.clock.now();
        let waiting = self.jobs.waiting(ours, now).await?;
        let leased = self.jobs.leased(ours, now).await?;
        let (prebuilds, building, unrouted) = Default::default();
        let mut queue = Queue { waiting, leased, prebuilds, building, unrouted, now };
        let waits = queue.of(deploys);
        if waits.is_empty() || queue.leased.is_empty() {
            return Ok(BTreeMap::new());
        }
        queue.prebuilds = self.prebuilds_of(&waits).await?;
        queue.unrouted = self.unrouted(to, &queue).await?;
        let waiting: Vec<&Job> = queue.deploys().collect();
        let named = waiting.iter().map(|job| job.kind.revision().clone()).collect();
        let projects = crate::prebuilds::projects_of(&waiting);
        queue.building = self.deployments.building(&projects, &named).await.map_err(DeployError::from)?;
        Ok(to.behind(&queue, deploys))
    }

    /// The apps deploys of `queue` wait for that a booked move takes elsewhere, and of which nothing is routed.
    async fn unrouted(&self, to: &WhereTo, queue: &Queue) -> Result<BTreeSet<App>, BuildError> {
        let mut unrouted = BTreeSet::new();
        for app in queue.deploys().map(app_of).collect::<BTreeSet<App>>() {
            let booked = to.placed(&app).and_then(|placed| booked_away(placed, &to.moving));
            if booked.is_some() && self.nothing_routed(&app.0, app.1).await? {
                unrouted.insert(app);
            }
        }
        Ok(unrouted)
    }
}

impl WhereTo {
    /// What each of `deploys` waits behind in its team's `queue`, by its revision. One that a server builds, or has built
    /// ahead, is not in the answer, nor one whose server is at work on nothing.
    pub fn behind(&self, queue: &Queue, deploys: &[&Revision]) -> BTreeMap<RevisionId, Behind> {
        let waits = queue.of(deploys);
        if waits.is_empty() || queue.leased.is_empty() {
            return BTreeMap::new();
        }
        let at_work = AtWork::of(&queue.waiting, &queue.leased, &BTreeSet::new(), queue.now);
        let goes_to = self.goes_to(queue, &at_work);
        let seen = Seen { to: self, queue, at_work, goes_to };
        let behind = |deploy: &Job| Some((deploy.kind.revision().clone(), seen.behind(deploy)?));
        waits.into_iter().filter_map(behind).collect()
    }

    /// The server each app that a deploy waits for goes to: where it is placed or moves to, or where placement would put
    /// it now. An app that no server takes is not in the answer.
    fn goes_to(&self, queue: &Queue, at_work: &AtWork) -> BTreeMap<App, ServerId> {
        let on = |app: &App| {
            let booked = self.placed(app).and_then(|placed| booked_away(placed, &self.moving));
            let moves = booked.filter(|_| queue.unrouted.contains(app)).map(|moved| moved.to.clone());
            moves.or_else(|| self.server_for(app, at_work).ok())
        };
        let apps: BTreeSet<App> = queue.deploys().map(app_of).collect();
        apps.into_iter().filter_map(|app| on(&app).map(|server| (app, server))).collect()
    }
}

/// What was read, and what was worked out of it, once for every deploy that waits.
struct Seen<'a> {
    to: &'a WhereTo,
    queue: &'a Queue,
    at_work: AtWork,
    /// The server each app's deploys are for.
    goes_to: BTreeMap<App, ServerId>,
}

impl Seen<'_> {
    /// What `deploy` waits behind; none when it is built ahead, or no server that it waits for is at work.
    fn behind(&self, deploy: &Job) -> Option<Behind> {
        let prebuild = self.queue.prebuilds.get(deploy.kind.revision());
        if matches!(prebuild, Some(Prebuild::Held(_) | Prebuild::Done)) {
            return None;
        }
        let app = app_of(deploy);
        let server = self.goes_to.get(&app)?;
        let (at, job) = self.working_on(server, deploy)?;
        let before: Vec<&Job> = self.queue.before(deploy).filter(|job| self.is_for(job, server)).collect();
        let earlier = |job: &Job| self.queue.is_earlier(job, deploy);
        let project = job.kind.app().0.clone();
        let works_on = if job.kind.is_run() {
            WorksOn::Command(project)
        } else if earlier(job) {
            WorksOn::EarlierDeploy(project)
        } else {
            WorksOn::Build(project)
        };
        // A bucket has a deploy built ahead when no other of its app comes first, and its app is on that server.
        let of_its_app = |job: &&Job| job.kind.is_deploy() && app_of(job) == app;
        let helped = self.to.placed(&app).is_some_and(|placed| &placed.server == server)
            && matches!(prebuild, None | Some(Prebuild::Queued))
            && !earlier(job)
            && !before.iter().any(|job| earlier(job))
            && !self.queue.leased.iter().any(|job| of_its_app(&job));
        Some(Behind {
            server: at.clone(),
            works_on,
            // The older deploy that is built ahead waits for its own server too: it is counted as what is built.
            before: before.iter().filter(|other| other.kind.revision() != job.kind.revision()).count(),
            could_build: if helped { self.idle_builder(server) } else { None },
        })
    }

    /// Whether `job`, a build that waits, is for `server`.
    fn is_for(&self, job: &Job, server: &ServerId) -> bool {
        let on = job.kind.only_for().or_else(|| self.goes_to.get(&app_of(job)));
        on == Some(server) && !self.queue.is_over(job)
    }

    /// The job `deploy` waits behind and the server at work on it: its own `server`'s, or another's build of an older
    /// deploy of its app.
    fn working_on<'b>(&'b self, server: &'b ServerId, deploy: &Job) -> Option<(&'b ServerId, &'b Job)> {
        if let Some(job) = self.queue.held_by(server) {
            return Some((server, job));
        }
        let earlier = self.queue.leased.iter().find(|job| self.queue.is_earlier(job, deploy))?;
        Some((earlier.lease.holder(self.queue.now)?, earlier))
    }

    /// The server that has nothing to do and could build ahead for `server`, which is at work, had the team a bucket
    /// (`may_build_for_busy`): the one with the lowest id.
    fn idle_builder(&self, server: &ServerId) -> Option<ServerId> {
        let busy = self.to.records.iter().find(|record| &record.id == server)?;
        let may = |idle: &&ServerRecord| {
            !self.at_work.holds(&idle.id) && may_build_for_busy(idle, busy, true, true, self.queue.now)
        };
        self.to.records.iter().filter(may).map(|idle| idle.id.clone()).min()
    }
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
