//! What each deploy that nobody has begun to build waits behind: the job its server is at work on, and the builds before
//! it. Everything is read once, however many deploys wait. The words are `weft_domain::placement::Behind`'s.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::placement::{Behind, WorksOn};
use weft_domain::{
    Job, JobId, JobState, Move, Need, NoPlacement, Placement, Prebuild, ProjectId, Revision, RevisionId,
    ServerCapacity, ServerId, ServerRecord, TeamId, Timestamp, may_build_for_busy, place, place_new,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::placing::{App, AtWork, app_of, is_of, room_of};

/// Where a team's deploys go, as its servers and placements were read.
#[derive(Debug)]
pub struct WhereTo {
    records: Vec<ServerRecord>,
    placements: Vec<Placement>,
    moving: Vec<Move>,
    room: Vec<ServerCapacity>,
}

impl WhereTo {
    /// Why no server can take `deploy` now, as a dry run of it would say; none when one can.
    pub fn nowhere_for(&self, deploy: &Revision) -> Option<NoPlacement> {
        let app = (deploy.project.clone(), deploy.environment);
        if self.placed(&app).is_some() {
            return None;
        }
        place(&Need::for_environment(app.1), &self.room).err()
    }

    fn placed(&self, app: &App) -> Option<&Placement> {
        self.placements.iter().find(|placement| is_of(placement, app))
    }
}

/// A team's jobs, as they were read: those that wait, then those under a live lease.
struct Queue {
    waiting: Vec<Job>,
    leased: Vec<Job>,
    now: Timestamp,
}

impl Queue {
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
    /// Where `team`'s deploys go now.
    pub async fn where_to(&self, team: &TeamId) -> Result<WhereTo, BuildError> {
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        let records = self.servers.list(team).await?;
        let moving = self.servers.moving_in(team).await?;
        let room = room_of(&records, &placements, &moving, &spreads, self.clock.now());
        Ok(WhereTo { records, placements, moving, room })
    }

    /// What each of `deploys` waits behind, by its revision, among the jobs of `ours`, its team's projects. One that a
    /// server builds, or has built ahead, is not in the answer, nor one whose server is at work on nothing.
    pub async fn behind(
        &self,
        to: &WhereTo,
        ours: &[ProjectId],
        deploys: &[&Revision],
    ) -> Result<BTreeMap<RevisionId, Behind>, BuildError> {
        let mut behind = BTreeMap::new();
        if deploys.is_empty() {
            return Ok(behind);
        }
        let now = self.clock.now();
        // Those that wait first: one handed out in between is then among both, and is being built.
        let waiting = self.jobs.waiting(ours, now).await?;
        let queue = Queue { leased: self.jobs.leased(ours, now).await?, waiting, now };
        let waits: Vec<&Job> = deploys.iter().filter_map(|r| queue.waiting_for(&r.id)).collect();
        if waits.is_empty() || queue.leased.is_empty() {
            return Ok(behind);
        }
        let prebuilds = self.prebuilds_of(&waits).await?;
        let at_work = AtWork::of(&queue.waiting, &queue.leased, &BTreeSet::new(), now);
        let goes_to = self.goes_to(to, &queue, &at_work).await?;
        let over = self.over(&queue).await?;
        let seen = Seen { to, queue: &queue, at_work, goes_to, over };
        for deploy in waits {
            let revision = deploy.kind.revision();
            behind.extend(seen.behind(deploy, prebuilds.get(revision)).map(|b| (revision.clone(), b)));
        }
        Ok(behind)
    }

    /// The server each app that a deploy waits for goes to: where it is placed or moves to, or where placement would put
    /// it now. An app that no server takes is not in the answer.
    async fn goes_to(
        &self,
        to: &WhereTo,
        queue: &Queue,
        at_work: &AtWork,
    ) -> Result<BTreeMap<App, ServerId>, BuildError> {
        let mut goes_to = BTreeMap::new();
        let apps: BTreeSet<App> =
            queue.waiting.iter().filter(|job| job.kind.is_deploy()).map(app_of).collect();
        for app in apps {
            let on = match self.server_of(&app, &to.placements, &to.moving).await? {
                Some(on) => Some(on),
                None => {
                    let doing = |id: &ServerId| at_work.of_server(id, &to.placements);
                    place_new(&Need::for_environment(app.1), &to.room, doing).ok()
                }
            };
            if let Some(on) = on {
                goes_to.insert(app, on);
            }
        }
        Ok(goes_to)
    }

    /// The deploys' jobs that wait though their deployment has ended, as one does whose prebuild failed: its server closes
    /// it with no work done, so nothing waits behind it.
    async fn over(&self, queue: &Queue) -> Result<BTreeSet<JobId>, BuildError> {
        let deploys: Vec<&Job> = queue.waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        let named = deploys.iter().map(|job| job.kind.revision().clone()).collect();
        let projects = crate::prebuilds::projects_of(&deploys);
        let building = self.deployments.building(&projects, &named).await.map_err(DeployError::from)?;
        let ended = deploys.into_iter().filter(|job| !building.contains(job.kind.revision()));
        Ok(ended.map(|job| job.id.clone()).collect())
    }
}

/// What was read, once for every deploy that waits.
struct Seen<'a> {
    to: &'a WhereTo,
    queue: &'a Queue,
    at_work: AtWork,
    /// The server each app's deploys are for.
    goes_to: BTreeMap<App, ServerId>,
    /// The jobs that nothing waits behind.
    over: BTreeSet<JobId>,
}

impl Seen<'_> {
    /// What `deploy`, whose prebuild is `prebuild`, waits behind; none when it is built ahead, or no server that it
    /// waits for is at work.
    fn behind(&self, deploy: &Job, prebuild: Option<&Prebuild>) -> Option<Behind> {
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
        on == Some(server) && !self.over.contains(&job.id)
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
