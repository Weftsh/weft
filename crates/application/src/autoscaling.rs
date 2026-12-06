//! The autoscaler (PRD, "Autoscaling"; decision 0025): servers, not replicas. Each tick builds the pool from
//! what agents report and where apps are placed, lets `weft_domain::autoscale::decide` choose, and acts in
//! the cloud account it may act in, or only says what it would do (dry run). Every action, and every
//! dry-run action or hold worth knowing, goes in the activity log with its reason.
//!
//! What keeps it safe is not here but in the stores: a server is created only after a reservation under the
//! account's limit (`CloudStore::reserve`, a compare-and-set), so two control planes ticking at once, or the
//! autoscaler and a person, never pass the limit (`specs/tla/Autoscaler.tla`).

use std::collections::BTreeSet;

use weft_domain::autoscale::decide;
use weft_domain::moves::with_bookings;
use weft_domain::{
    Activity, CloudAccount, CloudKind, CloudServer, Connection, EnvTarget, HoldReason, Job, MoveCause, Need,
    Pool, PoolServer, PoolState, ProjectId, Scaling, ScalingMode, ScalingPolicy, ServerId, ServerRecord,
    Standing, TeamId, Timestamp, capacities, explain, place,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, Clock, CloudStore, ComputeProvider, DomainStore, DomainStoreError,
    EdgeStore, Ids, JobQueue, JobQueueError, MoveStore, ProjectStore, ProjectStoreError, Sealer, ServerStore,
    ServerStoreError,
};

use crate::clouds::{CloudError, Clouds};
use crate::edge::guarded;
use crate::moving::{MoveError, Moving};
use crate::placing::app_of;
use crate::server_install::Release;
use crate::server_removal::{Kept, retire_empty};
use crate::whereabouts::Whereabouts;

/// Who the autoscaler is in the activity log.
pub const AUTOSCALER: &str = "autoscaler";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AutoscaleError {
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
    #[error(transparent)]
    Clouds(#[from] CloudError),
    #[error(transparent)]
    Jobs(#[from] JobQueueError),
    #[error(transparent)]
    Activity(#[from] ActivityStoreError),
    #[error(transparent)]
    Projects(#[from] ProjectStoreError),
    #[error(transparent)]
    Domains(#[from] DomainStoreError),
    #[error(transparent)]
    Moving(#[from] MoveError),
    #[error(
        "{server} still runs {apps} app(s): drain it first with `weft servers drain {server}`, which moves them to \
         the team's other servers"
    )]
    RunsApps { server: String, apps: usize },
}

#[derive(Debug)]
pub struct Autoscaling<'a, Sv, Cl, Q, A, Pr, D, X: ?Sized, I: ?Sized, C: ?Sized> {
    /// The team whose pool this is (decision 0041): it weighs, makes and removes only that team's servers,
    /// for that team's waiting apps, in that team's accounts, and writes in that team's log.
    pub team: &'a TeamId,
    pub servers: &'a Sv,
    pub clouds: &'a Cl,
    pub jobs: &'a Q,
    pub activity: &'a A,
    pub projects: &'a Pr,
    /// Custom domains: it moves no production one of them pins (`crate::pinned`).
    pub domains: &'a D,
    /// Whether this control plane publishes Weft's names.
    pub published: bool,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: ScalingPolicy,
}

impl<Sv, Cl, Q, A, Pr, D, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, X, I, C>
where
    Sv: ServerStore + MoveStore + EdgeStore,
    Cl: CloudStore,
    Q: JobQueue,
    A: ActivityStore,
    Pr: ProjectStore,
    D: DomainStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    pub(crate) fn cloud(&self) -> Clouds<'_, Cl, X, I, C> {
        Clouds { team: self.team, store: self.clouds, sealer: self.sealer, ids: self.ids, clock: self.clock }
    }

    fn moving(&self) -> Moving<'_, Sv, Pr, A, D, I, C> {
        Moving {
            team: self.team,
            servers: self.servers,
            projects: self.projects,
            activity: self.activity,
            domains: self.domains,
            published: self.published,
            ids: self.ids,
            clock: self.clock,
        }
    }

    /// One look at the pool and what came of it: the entry it wrote in the activity log, if it wrote one.
    pub async fn tick<'p, P: ComputeProvider + 'p>(
        &self,
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
        release: &Release<'_>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let accounts = self.clouds.accounts(self.team).await.map_err(CloudError::from)?;
        let Some(account) = accounts.into_iter().find(|a| a.scaling != ScalingMode::Off) else {
            return Ok(None);
        };
        let Some(provider) = provider_for(account.kind) else { return Ok(None) };
        let now = self.clock.now();
        let made: Vec<CloudServer> = self
            .clouds
            .servers(self.team)
            .await
            .map_err(CloudError::from)?
            .into_iter()
            .filter(|s| s.kind == account.kind)
            .collect();
        let records = self.servers.list(self.team).await?;
        // Its own entries only: people's changes share the log (decision 0029), and must not push its last
        // action out of sight of the cooldown.
        let recent = self.activity.recent_by(self.team, AUTOSCALER, 50).await?;
        if let Some(note) = self.upkeep(provider, account.kind, &made, &records).await? {
            return self.write(&recent, note).await;
        }
        if let Some(note) = self.finish_retired(provider, &made, &records).await? {
            return self.write(&recent, note).await;
        }
        let waiting = self.waiting(now).await?;
        let whereabouts = self.moving().whereabouts().await?;
        let pool = pool_of(&account, &made, &records, &whereabouts, &waiting, now);
        let last_action = recent.iter().find(|e| e.by == AUTOSCALER && e.done).map(|e| e.at);
        let decision = decide(&self.policy, &pool, last_action, now);
        let why = explain(&decision, &self.policy, &pool);
        let what = match account.scaling {
            ScalingMode::On => self.act(&decision, &account, &pool, &made, provider, release).await?,
            _ => Some((would(&decision, account.kind.as_str()), false)),
        };
        let Some((what, done)) =
            what.filter(|_| !matches!(decision, Scaling::Hold(r) if r != HoldReason::AtMaxServers))
        else {
            return Ok(None);
        };
        self.write(&recent, (what, why, done)).await
    }

    /// Does what `decision` says, through the store's compare-and-sets: what it did, in the activity log's
    /// words, or `None` when another control plane (or a person) got there first.
    async fn act<P: ComputeProvider>(
        &self,
        decision: &Scaling,
        account: &CloudAccount,
        pool: &Pool,
        made: &[CloudServer],
        provider: &P,
        release: &Release<'_>,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        let kind = account.kind.as_str();
        Ok(match decision {
            Scaling::Hold(HoldReason::AtMaxServers) => Some((account.held(), false)),
            Scaling::Hold(_) => None,
            Scaling::ScaleOut => match self.cloud().create_server(provider, account.kind, release).await {
                Ok((server, _)) => {
                    let kept = u32::try_from(made.len()).unwrap_or(u32::MAX).saturating_add(1);
                    Some((account.added(server.id.as_str(), kept), true))
                }
                Err(CloudError::AtLimit { .. }) => None,
                Err(error) => Some((format!("could not add a server in {kind}: {error}"), false)),
            },
            Scaling::Drain(id) if pool.servers.iter().any(|s| &s.id == id && s.apps > 0) => {
                self.drain_with_apps(id).await?
            }
            Scaling::Drain(id) => self
                .servers
                .stand(id, Standing::Active, Standing::Draining, true)
                .await?
                .then(|| (format!("draining {id}, which runs no apps, to remove it"), true)),
            Scaling::Undrain(id) => self
                .servers
                .stand(id, Standing::Draining, Standing::Active, false)
                .await?
                .then(|| (format!("kept {id}, which was being removed"), true)),
            Scaling::Destroy(id) => {
                let Some(server) = made.iter().find(|m| &m.id == id) else { return Ok(None) };
                if !self.servers.retire(id).await? {
                    return Ok(None);
                }
                Some(self.destroy(provider, server).await)
            }
        })
    }

    /// Drains `id`, moving its apps to the team's other servers one at a time (decision 0071): what it did, or
    /// `None` when another control plane got there first. The moves themselves are in the log as `Moving` books
    /// them; when the first app fits nowhere, the server is kept, and the log says why once.
    async fn drain_with_apps(&self, id: &ServerId) -> Result<Option<(String, bool)>, AutoscaleError> {
        match self.moving().drain_for(id.as_str(), MoveCause::Autoscaler, AUTOSCALER).await {
            Ok(drained) if drained.moving.is_some() => Ok(Some((
                format!(
                    "draining {id} to remove it: its apps move to the team's other servers, one at a time"
                ),
                true,
            ))),
            Ok(_) => Ok(None),
            Err(
                kept
                @ (MoveError::FitsNowhere { .. } | MoveError::Pinned { .. } | MoveError::Arriving { .. }),
            ) => Ok(Some((format!("kept {id}: {kept}"), false))),
            Err(other) => Err(other.into()),
        }
    }

    /// Asks the provider to destroy a retired server: what came of it.
    async fn destroy<P: ComputeProvider>(&self, provider: &P, server: &CloudServer) -> (String, bool) {
        let kind = server.kind.as_str();
        match self.destroy_server(provider, server).await {
            Ok(()) => (format!("destroyed {} in {kind}", server.id), true),
            Err(error) => {
                (format!("retired {}, which {kind} has not destroyed yet: {error}", server.id), false)
            }
        }
    }

    /// A server retired earlier that its provider has not destroyed yet is asked for again, first.
    async fn finish_retired<P: ComputeProvider>(
        &self,
        provider: &P,
        made: &[CloudServer],
        records: &[ServerRecord],
    ) -> Result<Option<(String, String, bool)>, AutoscaleError> {
        let retired =
            |m: &&CloudServer| records.iter().any(|r| r.id == m.id && r.standing == Standing::Retired);
        let Some(server) = made.iter().find(retired) else { return Ok(None) };
        let (what, done) = self.destroy(provider, server).await;
        Ok(Some((what, format!("{} was retired: it runs no apps and takes none", server.id), done)))
    }

    /// The jobs waiting for a server that are the team's: another team's apps are never placed on its servers,
    /// so they are no reason to add one (`specs/tla/Placement.tla`).
    async fn waiting(&self, now: Timestamp) -> Result<Vec<Job>, AutoscaleError> {
        let ours: BTreeSet<ProjectId> =
            self.projects.list(self.team).await?.into_iter().map(|project| project.id).collect();
        let waiting = self.jobs.waiting(now).await?;
        Ok(waiting.into_iter().filter(|job| ours.contains(&app_of(job).0)).collect())
    }

    /// Writes an entry, unless it is a hold or a dry run that says what the newest entry says already.
    async fn write(
        &self,
        recent: &[Activity],
        (what, why, done): (String, String, bool),
    ) -> Result<Option<Activity>, AutoscaleError> {
        let newest = recent.iter().find(|e| e.by == AUTOSCALER);
        if !done && newest.is_some_and(|e| !e.done && e.what == what) {
            return Ok(None);
        }
        let entry = Activity {
            team: self.team.clone(),
            at: self.clock.now(),
            by: AUTOSCALER.to_owned(),
            what,
            why,
            done,
        };
        self.activity.record(entry.clone()).await?;
        Ok(Some(entry))
    }

    /// A person removing a server Weft made: only one on which no app is placed, through the same
    /// compare-and-sets as the autoscaler (drained, then retired), so an app is never left on a server that is
    /// gone. A server whose agent never called in has nothing placed on it.
    pub async fn remove<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<(), AutoscaleError> {
        let records = self.servers.list(self.team).await?;
        if let Some(record) = records.iter().find(|r| r.id == server.id) {
            retire_empty(self.servers, record).await.map_err(|kept| match kept {
                Kept::RunsApps(apps) => AutoscaleError::RunsApps { server: server.id.to_string(), apps },
                Kept::Store(error) => AutoscaleError::Servers(error),
            })?;
        }
        self.destroy_server(provider, server).await?;
        Ok(())
    }

    /// Destroys `server`, but not while the team's edge names it or its address is routed to it (`guarded`).
    async fn destroy_server<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<(), CloudError> {
        let (_, token) = self.cloud().account(server.kind).await?;
        guarded(self.servers, provider, &token, server, self.cloud().destroy_server(provider, server)).await
    }
}

/// What a decision would do, in the activity log's words.
fn would(decision: &Scaling, kind: &str) -> String {
    match decision {
        Scaling::ScaleOut => format!("would add a server in {kind}"),
        Scaling::Drain(id) => format!("would move apps off {id} and remove it"),
        Scaling::Undrain(id) => format!("would keep {id}, which was being removed"),
        Scaling::Destroy(id) => format!("would destroy {id}"),
        Scaling::Hold(reason) => format!("would hold: {reason:?}"),
    }
}

/// The pool as the autoscaler sees it in `account`: online servers with what their apps set aside (and the room
/// a booked move holds), and the servers Weft made there that have not called in yet. Only those Weft made may be
/// removed, and only they count against the account's limit. An app moving off a server counts as one of its apps
/// until its move is over, and a pinned production that moved off it for as long as it forwards its domains, so
/// the server is not destroyed while it still forwards (decision 0071); a server running a pinned production keeps
/// its apps.
pub fn pool_of(
    account: &CloudAccount,
    made: &[CloudServer],
    records: &[ServerRecord],
    whereabouts: &Whereabouts,
    waiting: &[Job],
    now: Timestamp,
) -> Pool {
    let Whereabouts { placements, moving, pinned, .. } = whereabouts;
    let keeps = |server: &ServerId| {
        placements.iter().any(|p| {
            &p.server == server && p.environment == EnvTarget::Production && pinned.contains_key(&p.project)
        })
    };
    let online: Vec<ServerRecord> = records
        .iter()
        .filter(|r| r.connection(now) == Connection::Online && r.standing != Standing::Retired)
        .cloned()
        .collect();
    let room = with_bookings(capacities(&online, placements, None, now), moving);
    let mut servers: Vec<PoolServer> = room
        .iter()
        .zip(&online)
        .map(|(c, record)| PoolServer {
            id: c.id.clone(),
            state: if record.standing == Standing::Draining {
                PoolState::Draining
            } else {
                PoolState::Active
            },
            removable: made.iter().any(|m| m.id == c.id),
            movable: !keeps(&c.id),
            memory_total_mb: c.memory_total_mb,
            memory_reserved_mb: c.memory_reserved_mb,
            apps: u32::try_from(apps_on(&c.id, whereabouts)).unwrap_or(u32::MAX),
        })
        .collect();
    let called = |m: &&CloudServer| records.iter().any(|r| r.id == m.id);
    servers.extend(made.iter().filter(|m| !called(m)).map(|m| PoolServer {
        id: m.id.clone(),
        state: PoolState::Provisioning,
        removable: true,
        movable: true,
        memory_total_mb: 0,
        memory_reserved_mb: 0,
        apps: 0,
    }));
    let fixed = servers.iter().filter(|s| !s.removable).count();
    let gone_quiet = made.iter().filter(|m| !servers.iter().any(|s| s.id == m.id)).count();
    // `decide` compares the whole pool with the limit; the account's limit is on the servers Weft made.
    let limit = (account.max_servers as usize + fixed).saturating_sub(gone_quiet);
    let mut unplaceable: BTreeSet<(ProjectId, EnvTarget)> = BTreeSet::new();
    for app in waiting.iter().map(app_of) {
        let placed = placements.iter().any(|p| p.project == app.0 && p.environment == app.1);
        if !placed && place(&Need::for_environment(app.1), &room).is_err() {
            unplaceable.insert(app);
        }
    }
    let waiting_mb =
        unplaceable.iter().map(|(_, environment)| Need::for_environment(*environment).memory_mb).sum();
    Pool { servers, waiting_mb, max_servers: u32::try_from(limit).unwrap_or(u32::MAX) }
}

/// The apps placed on `server`, with those moving off it whose move is not over and those it still forwards for.
fn apps_on(server: &ServerId, whereabouts: &Whereabouts) -> usize {
    let Whereabouts { placements, moving, lingering, .. } = whereabouts;
    let placed = placements.iter().filter(|p| &p.server == server).count();
    let leaving = moving.iter().filter(|m| m.phase.in_flight() && &m.from == server);
    let leaving = leaving.filter(|m| !placements.iter().any(|p| m.of(p) && &p.server == server)).count();
    placed + leaving + lingering.iter().filter(|l| &l.from == server).count()
}

#[cfg(test)]
#[path = "autoscaling_tests.rs"]
mod tests;
