//! What a server that asks for work may be handed, and the one new app it may be given with it (decision 0247,
//! `specs/tla/Placement.tla`). An app that is placed nowhere is placed on the server that asks only when its deploy is
//! older than every job that server could be handed: the claim that places an app hands out that app's build and no
//! other, so no new app waits behind a job on a server that has just gone to work.

use std::collections::BTreeSet;

use weft_domain::{Job, JobId, ProjectId, ServerId, ServerRecord, TeamId, Timestamp};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;
use crate::placing::{App, AtWork, Placed, Placing, app_of};
use crate::prebuilds::Ahead;

/// What `server` may be handed as it asks.
pub(crate) struct Offer<'a> {
    pub(crate) server: &'a ServerId,
    /// Whether its agent takes runs (decision 0083).
    pub(crate) runs: bool,
    /// Its team's jobs that waited as it asked.
    pub(crate) waiting: &'a [Job],
    pub(crate) placed: Placed,
    pub(crate) ahead: Ahead,
    /// The app this claim placed on it.
    pub(crate) new: Option<App>,
    /// The jobs this claim took and closed with no work.
    pub(crate) closed: BTreeSet<JobId>,
}

impl Offer<'_> {
    /// Whether the server may take `job`: once a new app was placed on it, only that app's build.
    pub(crate) fn allows(&self, job: &Job) -> bool {
        let its_own = match (&self.new, job.kind.only_for()) {
            (Some(new), _) => job.kind.is_deploy() && app_of(job) == *new,
            (None, Some(asked)) => asked == self.server,
            (None, None) => job.kind.is_ahead() || self.placed.here.contains(&app_of(job)),
        };
        its_own && (self.runs || !job.kind.is_run()) && self.ahead.allows(job)
    }

    /// The apps placed nowhere whose deploy is older than every job the server could be handed now. A job that may not
    /// be handed out, as one whose prebuild a server holds, is not counted.
    fn new_apps(&self, leased: &[Job], now: Timestamp) -> Vec<App> {
        let beside = |job: &Job| {
            let key = job.kind.beside()?;
            self.waiting.iter().chain(leased).find(|other| other.kind.idempotency_key() == key)
        };
        let own = |job: &&Job| {
            !self.closed.contains(&job.id) && self.allows(job) && job.may_be_handed_out(beside(job), now)
        };
        let oldest = self.waiting.iter().filter(own).map(|job| job.created_at).min();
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
    /// Places the one new app this claim may place on the server that asks, one of `team`'s, if one goes to it before
    /// the team's other servers; its build is then all `offer` allows, or its prebuild is queued (decision 0094).
    pub(crate) async fn place_new_app(
        &self,
        offer: &mut Offer<'_>,
        team: &TeamId,
        projects: &[ProjectId],
        records: &[ServerRecord],
        bucket: bool,
    ) -> Result<(), BuildError> {
        if offer.new.is_some() || offer.placed.nowhere.is_empty() {
            return Ok(());
        }
        let now = self.clock.now();
        let leased = self.jobs.leased(projects, now).await?;
        let apps = offer.new_apps(&leased, now);
        if apps.is_empty() {
            return Ok(());
        }
        let at_work = AtWork::of(offer.waiting, &leased, &offer.ahead.held, now).asked_by(offer.server);
        let placing = Placing { servers: self.servers, clock: self.clock };
        let Some(app) = placing.place_one(offer.server, team, &apps, &at_work).await? else { return Ok(()) };
        let deploys: Vec<&Job> =
            offer.waiting.iter().filter(|job| job.kind.is_deploy() && app_of(job) == app).collect();
        self.hand_over(offer.server, records, bucket, &deploys, &mut offer.ahead).await?;
        offer.new = Some(app);
        Ok(())
    }

    /// Whether a deploy of an app with no server waits among `projects`' jobs, read again once `server` was handed a job:
    /// another server may take it now. One queued after this read finds the job's lease. The job is handed out already, so
    /// when this cannot be read it is still answered, and the others look for nothing.
    pub(crate) async fn a_new_app_waits(&self, server: &ServerId, projects: &[ProjectId]) -> bool {
        self.read_new_app_waits(server, projects).await.unwrap_or_else(|error| {
            tracing::warn!(%server, %error, "whether a new app waits could not be read: the held claims look again");
            true
        })
    }

    async fn read_new_app_waits(
        &self,
        server: &ServerId,
        projects: &[ProjectId],
    ) -> Result<bool, BuildError> {
        let waiting = self.jobs.waiting(projects, self.clock.now()).await?;
        let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        if deploys.is_empty() {
            return Ok(false);
        }
        let placing = Placing { servers: self.servers, clock: self.clock };
        Ok(!placing.placed(server, &deploys).await?.nowhere.is_empty())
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
