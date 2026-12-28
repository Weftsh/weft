//! What a pass of the autoscaler reads once for every team it looks at (decision 1240), and hands each team's look as
//! that team's part. A look may begin long after its pass read, or wait for a slow cloud, so it never goes by rows that
//! have grown old: it reads its own team's again.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::time::Duration;

use weft_domain::{
    Activity, CloudAccount, CloudServer, EdgeRecord, Job, Move, Placement, Project, ProjectId, ScalingPolicy,
    ServerId, ServerRecord, Spread, TeamId, Timestamp,
};
use weft_ports::{
    ActivityStore, Clock, CloudStore, DeploymentStore, DomainStore, EdgeOfEach, EdgeStore, JobQueue,
    JobQueueError, MetricStore, MoveStore, ProjectStore, ServerStore, ServerStoreError, StorageStore,
    StorageStoreError,
};

use crate::autoscaling::{AUTOSCALER, AutoscaleError};
use crate::billing::PlanOfEach;
use crate::clouds::CloudError;
use crate::lingering::{Lingering, lingering_off};
use crate::moving::MoveError;
use crate::only_builds::{OnlyBuilds, only_builds};
use crate::pinned::{Pinned, pinned_productions};
use crate::pool_load::Did;

/// The age at which rows are read again before a look goes by them.
pub const OLD_AFTER: Duration = Duration::from_secs(5);

/// Whether rows read at `read_at` are too old at `now` to go by, or from after it: a clock that was set back says nothing
/// of their age.
pub(crate) fn is_old(read_at: Timestamp, now: Timestamp) -> bool {
    !(read_at..read_at.plus(OLD_AFTER)).contains(&now)
}

/// How many of its own last entries a look goes by.
const LAST_ENTRIES: usize = 50;

/// What a pass read of some teams, and when.
#[derive(Clone)]
pub struct PoolRows {
    /// Before the first read, so that no row is older than it says.
    pub(crate) read_at: Timestamp,
    /// The cloud accounts, their tokens sealed.
    pub(crate) accounts: Vec<CloudAccount>,
    /// The servers made in a cloud.
    pub(crate) made: Vec<CloudServer>,
    /// Every server's record, the retired among them: without its record, a server made in a cloud reads as one that
    /// never called in.
    pub(crate) records: Vec<ServerRecord>,
    /// The autoscaler's own last entries, newest first within a team: people's changes share the log (decision 0029), and
    /// must not push its last action out of sight of the cooldown.
    pub(crate) recent: Vec<Activity>,
    /// Where apps are; `None` when it was not asked, and a look that needs it reads its own team's.
    pub(crate) apps: Option<AppRows>,
    /// The jobs of those apps that wait for a server, oldest first; `None` when it was not asked.
    waiting: Option<Vec<Job>>,
    /// The edge of each team it was asked for.
    edges: EdgeOfEach,
    buckets: Buckets,
    /// What those apps did by the minute; `None` when it was not asked.
    did: Option<Did>,
    /// Whether each team with a cloud account may add a server; `None` where no plan was read (`Billing::with_plans`).
    pub(crate) plans: Option<PlanOfEach>,
}

/// Where apps are, as the stores had it.
#[derive(Debug, Clone)]
pub struct AppRows {
    pub(crate) projects: Vec<Project>,
    /// Productions' spreads across servers (decision 0178).
    pub(crate) spreads: Vec<Spread>,
    pub(crate) placements: Vec<Placement>,
    /// The moves in flight.
    pub(crate) moving: Vec<Move>,
    /// `None` when it was not asked, and a look that needs it reads its own team's.
    pub(crate) pins: Option<Pins>,
    /// Those with their only build where they run; `None` when it was not asked, and a look that needs it reads its own
    /// team's. For choosing alone: a move or a spread reads it again as it is booked.
    pub(crate) only_builds: Option<OnlyBuilds>,
}

/// What custom domains on a server's address hold in place.
#[derive(Debug, Clone)]
pub(crate) struct Pins {
    pub(crate) pinned: Pinned,
    pub(crate) lingering: Vec<Lingering>,
}

impl Pins {
    /// The productions of `apps` that custom domains pin, and what `records`, their teams' servers, still forward for them.
    pub(crate) async fn read(
        domains: &(impl DomainStore + ?Sized),
        servers: &(impl MoveStore + ?Sized),
        published: bool,
        apps: &AppRows,
        records: &[ServerRecord],
    ) -> Result<Self, MoveError> {
        let ids: Vec<ProjectId> = apps.projects.iter().map(|project| project.id.clone()).collect();
        let pinned = pinned_productions(domains, &ids, published).await?;
        let lingering = lingering_off(servers, &pinned, &apps.placements, records).await?;
        Ok(Self { pinned, lingering })
    }

    /// Those of the projects in `theirs`.
    fn of(&self, theirs: &BTreeSet<&ProjectId>) -> Self {
        let pinned = self.pinned.iter().filter(|(project, _)| theirs.contains(project));
        Self {
            pinned: pinned.map(|(project, domains)| (project.clone(), domains.clone())).collect(),
            lingering: self.lingering.iter().filter(|one| theirs.contains(&one.project)).cloned().collect(),
        }
    }
}

impl AppRows {
    /// Those of `teams`: the projects of one alone where only one is read for, and every team's of all the rest, for `of`
    /// to cut down. `spreads`, every team's too, were read before: a failover makes a spread the app's home in one
    /// transaction, so with the placements read first the app would be on neither server (`must-fail-placements` of
    /// `specs/tla/SpreadTable.tla`). The moves come last, so that an app that switches in between is still on the server it
    /// leaves.
    pub async fn read(
        projects: &(impl ProjectStore + ?Sized),
        servers: &(impl ServerStore + MoveStore + ?Sized),
        spreads: Vec<Spread>,
        teams: &[TeamId],
    ) -> Result<Self, MoveError> {
        let projects = match teams {
            [team] => projects.list(team).await?,
            // ast-grep-ignore: every-teams-rows-for-one -- a pass's, once for every team.
            _ => projects.all().await?,
        };
        // ast-grep-ignore: every-teams-rows-for-one -- every team's look goes by them (decision 1240).
        let placements = servers.placements().await?;
        // ast-grep-ignore: every-teams-rows-for-one -- as the placements.
        let moving = servers.moving().await?;
        Ok(Self { projects, spreads, placements, moving, pins: None, only_builds: None })
    }

    /// `team`'s part, `servers` being its servers: an app is its own by its project, and by the server it is on, where it
    /// takes room whatever is known of its project.
    pub(crate) fn of(&self, team: &TeamId, servers: &[ServerRecord]) -> Self {
        let projects: Vec<Project> = self.projects.iter().filter(|p| &p.team == team).cloned().collect();
        let theirs: BTreeSet<&ProjectId> = projects.iter().map(|project| &project.id).collect();
        let on: BTreeSet<&ServerId> = servers.iter().map(|server| &server.id).collect();
        let ours = |placed: &&Placement| on.contains(&placed.server) || theirs.contains(&placed.project);
        Self {
            pins: self.pins.as_ref().map(|pins| pins.of(&theirs)),
            only_builds: self
                .only_builds
                .as_ref()
                .map(|apps| apps.iter().filter(|(project, _)| theirs.contains(project)).cloned().collect()),
            spreads: self.spreads.iter().filter(|spread| &spread.team == team).cloned().collect(),
            placements: self.placements.iter().filter(ours).cloned().collect(),
            moving: self.moving.iter().filter(|moving| &moving.team == team).cloned().collect(),
            projects,
        }
    }
}

/// Which teams have a bucket, as far as it was read. Nothing else of a bucket is kept.
#[derive(Debug, Clone)]
enum Buckets {
    /// It was not asked: a look goes by what it was told.
    Unasked,
    Each(BTreeMap<TeamId, Result<bool, StorageStoreError>>),
    /// The read for all of them failed.
    Unread(StorageStoreError),
}

/// `team`'s part of what was read of each of some teams.
fn only<T: Clone>(each: &BTreeMap<TeamId, T>, team: &TeamId) -> BTreeMap<TeamId, T> {
    each.get(team).map(|one| (team.clone(), one.clone())).into_iter().collect()
}

/// Without what it holds, which is many teams' sealed tokens among others.
impl fmt::Debug for PoolRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PoolRows").field("read_at", &self.read_at).finish_non_exhaustive()
    }
}

impl PoolRows {
    /// Those of `teams`, but for where their apps are and their buckets. What a cloud has made is read before the servers'
    /// records: one that calls in between the two then has its record, and is not taken for one that never did. What the
    /// autoscaler did comes after both: of a change made in between, a look then sees at least that it has to cool down.
    pub async fn read(
        clouds: &impl CloudStore,
        servers: &impl ServerStore,
        activity: &impl ActivityStore,
        clock: &(impl Clock + ?Sized),
        teams: &[TeamId],
    ) -> Result<Self, AutoscaleError> {
        let read_at = clock.now();
        let accounts = clouds.accounts_of(teams).await.map_err(CloudError::from)?;
        let made = clouds.servers_of(teams).await.map_err(CloudError::from)?;
        let records = servers.list_of(teams).await?;
        let recent = activity.recent_by_of(teams, AUTOSCALER, LAST_ENTRIES).await?;
        let (apps, waiting, edges) = (None, None, EdgeOfEach::new());
        let (buckets, did, plans) = (Buckets::Unasked, None, None);
        Ok(Self { read_at, accounts, made, records, recent, apps, waiting, edges, buckets, did, plans })
    }

    /// These, and where apps are. The first read of all, that of the spreads, began at `since`: every row is as old.
    #[must_use]
    pub fn with_apps(self, apps: AppRows, since: Timestamp) -> Self {
        Self { read_at: since, apps: Some(apps), ..self }
    }

    /// These, and what hangs on where apps are, which was read before: the productions custom domains pin (`published` as
    /// `Autoscaling` has it), and the jobs that wait for a server.
    pub async fn with_pins_and_waiting(
        mut self,
        domains: &impl DomainStore,
        servers: &impl MoveStore,
        published: bool,
        jobs: &impl JobQueue,
        clock: &(impl Clock + ?Sized),
    ) -> Result<Self, AutoscaleError> {
        let Some(apps) = &mut self.apps else { return Ok(self) };
        apps.pins = Some(Pins::read(domains, servers, published, apps, &self.records).await?);
        let ids: Vec<ProjectId> = apps.projects.iter().map(|project| project.id.clone()).collect();
        self.waiting = Some(jobs.waiting(&ids, clock.now()).await?);
        Ok(self)
    }

    /// These, and the edge of each of `teams`, those they were read for. One that does not read back is that team's own
    /// failure, never "none", with which its server would look free to remove.
    pub async fn with_edges(
        self,
        servers: &impl EdgeStore,
        teams: &[TeamId],
    ) -> Result<Self, ServerStoreError> {
        Ok(Self { edges: servers.edges_of(teams).await?, ..self })
    }

    /// These, and which of `teams`, those they were read for, have a bucket. A read that fails stops no look: each goes on
    /// as one that cannot tell. Asked for one team, the failure is that team's own.
    #[must_use]
    pub async fn with_buckets(self, storage: &impl StorageStore, teams: &[TeamId]) -> Self {
        let buckets = match (storage.connections_of(teams).await, teams) {
            (Ok(each), _) => {
                let has = |(team, one): (_, Result<Option<_>, _>)| (team, one.map(|bucket| bucket.is_some()));
                Buckets::Each(each.into_iter().map(has).collect())
            }
            (Err(error), [team]) => Buckets::Each(BTreeMap::from([(team.clone(), Err(error))])),
            (Err(error), _) => Buckets::Unread(error),
        };
        Self { buckets, ..self }
    }

    /// These, and what hangs on where apps are and on the buckets, both read before: what the placed apps of `teams`, those
    /// they were read for, did by the minute, and which have their only build where they run. Of a team with a bucket none
    /// does, and none of its builds is read.
    pub async fn with_loads_and_only_builds(
        mut self,
        (metrics, deployments): (&impl MetricStore, &impl DeploymentStore),
        policy: &ScalingPolicy,
        clock: &(impl Clock + ?Sized),
        teams: &[TeamId],
    ) -> Result<Self, AutoscaleError> {
        let Some(mut apps) = self.apps.take() else { return Ok(self) };
        let without = teams.iter().filter(|team| self.bucket(team, None) != Some(true)).collect();
        let of = |teams: BTreeSet<&TeamId>| {
            apps.projects.iter().filter(|project| teams.contains(&project.team)).collect::<Vec<_>>()
        };
        if !matches!(self.buckets, Buckets::Unasked) {
            // An app that has its only build there and one that may have it are the same to a look: it chooses neither.
            let only_here = only_builds(deployments, None, of(without), &apps.placements).await?;
            apps.only_builds = Some(only_here);
        }
        let looked_at = of(teams.iter().collect());
        let did = Did::read((metrics, deployments), policy, looked_at, &apps.placements, clock.now()).await?;
        Ok(Self { apps: Some(apps), did: Some(did), ..self })
    }

    /// Why it could not be read of any team whether it has a bucket: for whoever read these to say once, as no look does.
    pub fn buckets_unread(&self) -> Option<&StorageStoreError> {
        match &self.buckets {
            Buckets::Unread(error) => Some(error),
            Buckets::Unasked | Buckets::Each(_) => None,
        }
    }

    /// Whether `team` has a bucket, `None` when that could not be read; `told` where it was not asked.
    pub(crate) fn bucket(&self, team: &TeamId, told: Option<bool>) -> Option<bool> {
        match &self.buckets {
            Buckets::Unasked => told,
            Buckets::Each(each) => each.get(team)?.as_ref().ok().copied(),
            Buckets::Unread(_) => None,
        }
    }

    /// Why `team`'s own bucket could not be read, for its look to say.
    pub(crate) fn bucket_unread(&self, team: &TeamId) -> Option<String> {
        let Buckets::Each(each) = &self.buckets else { return None };
        each.get(team)?.as_ref().err().map(ToString::to_string)
    }

    /// The jobs that wait for a server and are of `projects`, all of the one team's these are for: another team's apps are
    /// never placed on its servers, so they are no reason to add one (`specs/tla/Placement.tla`). Read now where it was not
    /// asked.
    pub(crate) async fn waiting(
        &mut self,
        jobs: &impl JobQueue,
        projects: &[Project],
        now: Timestamp,
    ) -> Result<Vec<Job>, JobQueueError> {
        if let Some(read) = self.waiting.take() {
            return Ok(read);
        }
        let ours: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        jobs.waiting(&ours, now).await
    }

    /// What `projects`, all of the one team's these are for, did where `placements` have them. Read now where it was not
    /// asked.
    pub(crate) async fn did(
        &mut self,
        stores: (&impl MetricStore, &impl DeploymentStore),
        policy: &ScalingPolicy,
        projects: &[Project],
        placements: &[Placement],
        now: Timestamp,
    ) -> Result<Did, AutoscaleError> {
        match self.did.take() {
            Some(read) => Ok(read),
            None => Did::read(stores, policy, projects, placements, now).await,
        }
    }

    /// `team`'s edge, or why it could not be read. Read now where it was not asked.
    pub(crate) async fn edge(
        &mut self,
        servers: &impl EdgeStore,
        team: &TeamId,
    ) -> Result<Option<EdgeRecord>, ServerStoreError> {
        match self.edges.remove(team) {
            Some(read) => read,
            None => servers.edge(team).await,
        }
    }

    /// `team`'s part, as old as the whole.
    pub(crate) fn of(&self, team: &TeamId) -> Self {
        let records: Vec<ServerRecord> =
            self.records.iter().filter(|record| &record.team == team).cloned().collect();
        let apps = self.apps.as_ref().map(|apps| apps.of(team, &records));
        let projects = apps.iter().flat_map(|apps| &apps.projects);
        let theirs: BTreeSet<&ProjectId> = projects.map(|project| &project.id).collect();
        let ours = |job: &&Job| theirs.contains(job.kind.app().0);
        Self {
            read_at: self.read_at,
            did: self.did.as_ref().map(|did| did.of(&theirs)),
            waiting: self.waiting.as_ref().map(|jobs| jobs.iter().filter(ours).cloned().collect()),
            edges: only(&self.edges, team),
            plans: self.plans.as_ref().map(|plans| only(plans, team)),
            apps,
            accounts: self.accounts.iter().filter(|account| &account.team == team).cloned().collect(),
            made: self.made.iter().filter(|server| &server.team == team).cloned().collect(),
            records,
            recent: self.recent.iter().filter(|entry| &entry.team == team).cloned().collect(),
            buckets: match &self.buckets {
                Buckets::Each(each) => Buckets::Each(only(each, team)),
                other => other.clone(),
            },
        }
    }

    /// These, or what `again` reads if they are old at `clock`'s now.
    pub(crate) async fn fresh<F>(
        self,
        clock: &(impl Clock + ?Sized),
        again: impl Fn() -> F,
    ) -> Result<Self, AutoscaleError>
    where
        F: Future<Output = Result<Self, AutoscaleError>>,
    {
        if is_old(self.read_at, clock.now()) { again().await } else { Ok(self) }
    }

    /// `fresh`, for rows an upkeep has worked on: the last entries stay as it left them. It took out of them what still
    /// stands, so that the last word on the pool is found behind it, and reading them again would bring that back.
    pub(crate) async fn fresh_after_upkeep<F>(
        mut self,
        clock: &(impl Clock + ?Sized),
        again: impl Fn() -> F,
    ) -> Result<Self, AutoscaleError>
    where
        F: Future<Output = Result<Self, AutoscaleError>>,
    {
        let recent = std::mem::take(&mut self.recent);
        Ok(Self { recent, ..self.fresh(clock, again).await? })
    }
}
