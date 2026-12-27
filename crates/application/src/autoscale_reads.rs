//! What a pass of the autoscaler reads once for every team it looks at (decision 1240), and hands each team's look as
//! that team's part. A look may begin long after its pass read, or wait for a slow cloud, so it never goes by rows that
//! have grown old: it reads its own team's again.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::time::Duration;

use weft_domain::{
    Activity, CloudAccount, CloudServer, Move, Placement, Project, ProjectId, ServerId, ServerRecord, Spread,
    TeamId, Timestamp,
};
use weft_ports::{
    ActivityStore, Clock, CloudStore, MoveStore, ProjectStore, ServerStore, StorageStore, StorageStoreError,
};

use crate::autoscaling::{AUTOSCALER, AutoscaleError};
use crate::clouds::CloudError;
use crate::moving::MoveError;

/// The age at which rows are read again before a look goes by them.
pub const OLD_AFTER: Duration = Duration::from_secs(5);

/// How many of its own last entries a look goes by.
const LAST_ENTRIES: usize = 50;

/// What a pass read of some teams, and when.
#[derive(Clone)]
pub struct PoolRows {
    /// Before the first read, so that no row is older than it says.
    read_at: Timestamp,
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
    buckets: Buckets,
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
            _ => projects.all().await?,
        };
        let placements = servers.placements().await?;
        let moving = servers.moving().await?;
        Ok(Self { projects, spreads, placements, moving })
    }

    /// `team`'s part, `servers` being its servers: an app is its own by its project, and by the server it is on, where it
    /// takes room whatever is known of its project.
    pub(crate) fn of(&self, team: &TeamId, servers: &[ServerRecord]) -> Self {
        let projects: Vec<Project> = self.projects.iter().filter(|p| &p.team == team).cloned().collect();
        let theirs: BTreeSet<&ProjectId> = projects.iter().map(|project| &project.id).collect();
        let on: BTreeSet<&ServerId> = servers.iter().map(|server| &server.id).collect();
        let ours = |placed: &&Placement| on.contains(&placed.server) || theirs.contains(&placed.project);
        Self {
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
        Ok(Self { read_at, accounts, made, records, recent, apps: None, buckets: Buckets::Unasked })
    }

    /// These, and where apps are. The first read of all, that of the spreads, began at `since`: every row is as old.
    #[must_use]
    pub fn with_apps(self, apps: AppRows, since: Timestamp) -> Self {
        Self { read_at: since, apps: Some(apps), ..self }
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

    /// `team`'s part, as old as the whole.
    pub(crate) fn of(&self, team: &TeamId) -> Self {
        let records: Vec<ServerRecord> =
            self.records.iter().filter(|record| &record.team == team).cloned().collect();
        Self {
            read_at: self.read_at,
            apps: self.apps.as_ref().map(|apps| apps.of(team, &records)),
            accounts: self.accounts.iter().filter(|account| &account.team == team).cloned().collect(),
            made: self.made.iter().filter(|server| &server.team == team).cloned().collect(),
            records,
            recent: self.recent.iter().filter(|entry| &entry.team == team).cloned().collect(),
            buckets: match &self.buckets {
                Buckets::Each(each) => Buckets::Each(
                    each.get_key_value(team).map(|(t, one)| (t.clone(), one.clone())).into_iter().collect(),
                ),
                other => other.clone(),
            },
        }
    }

    /// These, or what `again` reads if they are old at `clock`'s now, or from after it: a clock that was set back says
    /// nothing of their age.
    pub(crate) async fn fresh<F>(
        self,
        clock: &(impl Clock + ?Sized),
        again: impl Fn() -> F,
    ) -> Result<Self, AutoscaleError>
    where
        F: Future<Output = Result<Self, AutoscaleError>>,
    {
        if (self.read_at..self.read_at.plus(OLD_AFTER)).contains(&clock.now()) {
            return Ok(self);
        }
        again().await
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
