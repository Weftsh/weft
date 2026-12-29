//! What a server that asks for work may be handed, and the one new app it may be given with it (decision 0247,
//! `specs/tla/Placement.tla`). An app that is placed nowhere is placed on the server that asks only when its deploy is
//! older than every job that server could be handed: the claim that places an app hands out that app's build and no
//! other, so no new app waits behind a job on a server that has just gone to work.

use std::collections::BTreeSet;

use weft_domain::{Job, JobId, JobState, Project, ProjectId, ServerId, ServerRecord, TeamId, Timestamp};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::build_policy::{Claim, ClaimFailed};
use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::placing::{App, AtWork, Placed, Placing, WhereTo, app_of, ids_of};
use crate::prebuilds::Ahead;
use crate::waiting::Queue;

/// What a server that asks for work has just read of its team, all of it at one moment, where nothing of it is to be
/// ended first: no lease that ran out of its last attempt and no end untold, no build of what was removed, and no deploy
/// the plan holds back. Any of those is `Builds::claim_for`'s, which reads for itself. What a stop of its project passed by
/// may be among it, and is ended by whoever chooses from it.
#[derive(Debug)]
pub struct LookedAt {
    /// All of the team's.
    pub projects: Vec<Project>,
    pub to: WhereTo,
    pub queue: Queue,
}

/// What a claim chooses from.
#[derive(Debug, Default)]
pub(crate) struct ToHandOut {
    /// The team's jobs that wait and may go on, the oldest first; with none, nothing else was read.
    pub(crate) waiting: Vec<Job>,
    pub(crate) leased: Vec<Job>,
    /// Where the apps of the deploys among `waiting` are.
    pub(crate) placed: Placed,
    pub(crate) records: Vec<ServerRecord>,
    /// The deployments that ended as this was read.
    pub(crate) ended: crate::Ended,
}

/// What `server` may be handed as it asks.
pub(crate) struct Offer<'a> {
    pub(crate) server: &'a ServerId,
    /// Whether its agent takes runs (decision 0083).
    pub(crate) runs: bool,
    /// Its team's jobs that waited as it asked.
    pub(crate) waiting: &'a [Job],
    /// Its team's jobs under a live lease, read after those that waited.
    pub(crate) leased: &'a [Job],
    pub(crate) placed: Placed,
    pub(crate) ahead: Ahead,
    /// The app this claim placed on it.
    pub(crate) new: Option<App>,
    /// The jobs this claim took and closed with no work.
    pub(crate) closed: BTreeSet<JobId>,
    /// The jobs this claim leaves where they are: a deploy its server has no room for (decision 0257), or a job that was
    /// not there to take any more. They wait still, and so do the newer deploys of the same app.
    pub(crate) passed: BTreeSet<JobId>,
}

impl<'a> Offer<'a> {
    /// Whether the server may take `job`: once a new app was placed on it, only that app's build.
    fn allows(&self, job: &Job) -> bool {
        let its_own = match (&self.new, job.kind.only_for()) {
            (Some(new), _) => job.kind.is_deploy() && app_of(job) == *new,
            (None, Some(asked)) => asked == self.server,
            (None, None) => job.kind.is_ahead() || self.placed.here.contains(&app_of(job)),
        };
        its_own
            && !self.closed.contains(&job.id)
            && !self.passed.contains(&job.id)
            && (self.runs || !job.kind.is_run())
            && self.ahead.allows(job)
            && !self.comes_later(job)
    }

    /// The jobs the server could be handed now, `leased` being those under a live lease, oldest first as they were queued.
    /// One that may not be handed out, as a deploy whose prebuild a server holds, is not among them.
    fn could_take<'b>(&'b self, leased: &'b [Job], now: Timestamp) -> impl Iterator<Item = &'a Job> + 'b {
        let waiting = self.waiting;
        waiting.iter().filter(move |job| {
            let key = job.kind.beside();
            let is_beside = |other: &&Job| Some(other.kind.idempotency_key()) == key;
            let beside = key.as_ref().and_then(|_| waiting.iter().chain(leased).find(is_beside));
            self.allows(job) && job.may_be_handed_out(beside, now)
        })
    }

    /// The job the server is to be handed first.
    pub(crate) fn next(&self, now: Timestamp) -> Option<&'a Job> {
        self.could_take(self.leased, now).next()
    }

    /// Whether `job` is a deploy of an app of which an older one waits still, or another server is at work on one: a server
    /// that leaves the older one to its builder does not go on to the newer (`BuildServers.tla`'s `must-fail-newer`). What
    /// a server that asks holds itself it left behind when it was started again, and only one that hands its builds over
    /// waits for that: it would build the newer one itself.
    fn comes_later(&self, job: &Job) -> bool {
        let of_its_app =
            |other: &Job| other.kind.is_deploy() && other.id != job.id && other.kind.app() == job.kind.app();
        let waits = |other: &Job| of_its_app(other) && !self.closed.contains(&other.id);
        let is_built = |other: &Job| {
            let left_behind =
                matches!(&other.lease.state, JobState::Leased { server, .. } if server == self.server);
            of_its_app(other) && (!left_behind || self.ahead.hands_over)
        };
        job.kind.is_deploy()
            && (self.waiting.iter().take_while(|other| other.id != job.id).any(waits)
                || self.leased.iter().any(is_built))
    }

    /// The apps placed nowhere whose deploy is older than every job the server could be handed now.
    fn new_apps(&self, leased: &[Job], now: Timestamp) -> Vec<App> {
        let oldest = self.could_take(leased, now).map(|job| job.created_at).min();
        let older = |app: &&App| {
            let its = |job: &&Job| job.kind.is_deploy() && app_of(job) == **app;
            let deploy = self.waiting.iter().filter(its).map(|job| job.created_at).min();
            oldest.is_none_or(|oldest| deploy.is_some_and(|deploy| deploy < oldest))
        };
        self.placed.nowhere.iter().filter(older).cloned().collect()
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
    /// `claim_for` for a server whose look has just `looked`, read after its claim subscribed (`specs/tla/HeldClaim.tla`):
    /// what was read then chooses the job, and is not read again. The steps that take it judge it again, each under its
    /// lock.
    pub async fn claim_by_look(
        &self,
        server: &ServerId,
        team: &TeamId,
        bucket: bool,
        runs: bool,
        looked: &LookedAt,
    ) -> Result<Claim, ClaimFailed> {
        let read = self.of_the_look(server, runs, looked).await;
        self.claim_among(server, (team, &looked.projects), bucket, runs, read).await
    }

    /// The claim of what was `read`, with the spreads it changed however it ends.
    pub(crate) async fn claim_among(
        &self,
        server: &ServerId,
        of: (&TeamId, &[Project]),
        bucket: bool,
        runs: bool,
        read: Result<ToHandOut, BuildError>,
    ) -> Result<Claim, ClaimFailed> {
        let mut spreads = Vec::new();
        let claimed = match read {
            Ok(read) => self.claim_changing(server, of, bucket, runs, read, &mut spreads).await,
            Err(error) => Err(error),
        };
        match claimed {
            Ok(claim) => Ok(Claim { spreads, ..claim }),
            Err(error) => Err(ClaimFailed { error, spreads }),
        }
    }

    /// What `server`, one of `team`'s, may choose from, all of it read now, and what is over ended first.
    pub(crate) async fn read_to_hand_out(
        &self,
        server: &ServerId,
        team: &TeamId,
        ours: &[Project],
        runs: bool,
    ) -> Result<ToHandOut, BuildError> {
        let projects = &ids_of(ours);
        let mut ended = self.expire().await?;
        let now = self.clock.now();
        let mut waiting = self.jobs.waiting(projects, now).await?;
        waiting.retain(|job| runs || !job.kind.is_run());
        let waiting = self.without_removed(server, waiting, &mut ended).await?;
        let waiting = self.without_passed(server, ours, waiting, &mut ended).await?;
        let waiting = self.let_on(server, team, waiting, &mut ended).await?;
        if waiting.is_empty() {
            return Ok(ToHandOut { ended, ..ToHandOut::default() });
        }
        // A rebuild is for the one server that asked for it, and a prebuild for any build server: neither places.
        let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        let (mut placed, mut leased) = (Placed::default(), Vec::new());
        // Where the apps are is read for a deploy alone: another job may wait long for a server that is away.
        if !deploys.is_empty() {
            placed = Placing { servers: self.servers, clock: self.clock }.placed(server, &deploys).await?;
            let moving = self.servers.moving_in(team).await?;
            self.hand_to_move_target(server, &moving, &deploys, &mut placed.here).await?;
            leased = self.jobs.leased(projects, now).await?;
        }
        let records = self.servers.list(team).await?;
        Ok(ToHandOut { waiting, leased, placed, records, ended })
    }

    /// The same by what `server` has just `looked` at. Of a deploy's build, `settle` asks once more whether it was removed
    /// as the job is taken. Of any other nothing does, so while one waits that is read here, after the look.
    pub(crate) async fn of_the_look(
        &self,
        server: &ServerId,
        runs: bool,
        looked: &LookedAt,
    ) -> Result<ToHandOut, BuildError> {
        let LookedAt { projects, to, queue } = looked;
        let mut ended = crate::Ended::default();
        let mut waiting: Vec<Job> =
            queue.waiting.iter().filter(|job| runs || !job.kind.is_run()).cloned().collect();
        if waiting.iter().any(|job| !job.kind.is_run() && !job.kind.is_deploy()) {
            waiting = self.without_removed(server, waiting, &mut ended).await?;
        }
        waiting = self.without_passed(server, projects, waiting, &mut ended).await?;
        let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        let mut placed = Placed::among(server, &to.placements, &deploys);
        self.hand_to_move_target(server, &to.moving, &deploys, &mut placed.here).await?;
        let (leased, records) = (queue.leased.clone(), to.records.clone());
        Ok(ToHandOut { waiting, leased, placed, records, ended })
    }

    /// Places the one new app this claim may place on the server that asks, one of `team`'s, if one goes to it before
    /// the team's other servers, `ours` being the team's projects; its build is then all `offer` allows, or its prebuild
    /// is queued (decision 0094).
    pub(crate) async fn place_new_app(
        &self,
        offer: &mut Offer<'_>,
        team: &TeamId,
        ours: &[Project],
        records: &[ServerRecord],
        bucket: bool,
    ) -> Result<(), BuildError> {
        if offer.new.is_some() || offer.placed.nowhere.is_empty() {
            return Ok(());
        }
        let now = self.clock.now();
        let leased = self.jobs.leased(&ids_of(ours), now).await?;
        let apps = offer.new_apps(&leased, now);
        if apps.is_empty() {
            return Ok(());
        }
        let at_work = AtWork::of(offer.waiting, &leased, &offer.ahead.held, now).asked_by(offer.server);
        let placing = Placing { servers: self.servers, clock: self.clock };
        let Some(app) = placing.place_one(offer.server, team, ours, &apps, &at_work).await? else {
            return Ok(());
        };
        let deploys: Vec<&Job> =
            offer.waiting.iter().filter(|job| job.kind.is_deploy() && app_of(job) == app).collect();
        self.hand_over(offer.server, records, bucket, &deploys, &mut offer.ahead).await?;
        offer.new = Some(app);
        Ok(())
    }

    /// Whether a deploy of an app with no server waits among `projects`' jobs, and whether one of an app on `server` does
    /// that another may build ahead (`helped`), read again once `server` was handed `job`: another server may take it now.
    /// One queued after this read finds the job's lease. The job is handed out already, so when this cannot be read it is
    /// still answered, and the others look for nothing.
    pub(crate) async fn left_for_others(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        job: &Job,
        helped: bool,
    ) -> (bool, bool) {
        self.read_left_for_others(server, projects, job, helped).await.unwrap_or_else(|error| {
            tracing::warn!(%server, %error, "what waits for others could not be read: the held claims look again");
            (true, true)
        })
    }

    async fn read_left_for_others(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
        job: &Job,
        helped: bool,
    ) -> Result<(bool, bool), BuildError> {
        let waiting = self.jobs.waiting(projects, self.clock.now()).await?;
        let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        if deploys.is_empty() {
            return Ok((false, false));
        }
        let placing = Placing { servers: self.servers, clock: self.clock };
        let Placed { mut here, nowhere } = placing.placed(server, &deploys).await?;
        if job.kind.is_deploy() {
            // Its app's newer deploys wait until it has ended.
            here.remove(&app_of(job));
        }
        Ok((!nowhere.is_empty(), helped && !here.is_empty()))
    }

    /// Which servers are at work on the jobs of `projects`.
    pub(crate) async fn at_work(&self, projects: &[ProjectId]) -> Result<AtWork, BuildError> {
        if projects.is_empty() {
            return Ok(AtWork::default());
        }
        let now = self.clock.now();
        let waiting = self.jobs.waiting(projects, now).await?;
        let leased = self.jobs.leased(projects, now).await?;
        Ok(AtWork::of(&waiting, &leased, &BTreeSet::new(), now))
    }
}

#[cfg(test)]
#[path = "offers_tests.rs"]
mod tests;
