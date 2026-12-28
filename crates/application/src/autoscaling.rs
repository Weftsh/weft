//! The autoscaler (PRD, "Autoscaling"; decision 0025): servers, not replicas. Each tick builds the pool from
//! what agents report and where apps are placed, lets `weft_domain::autoscale::decide` choose, and acts in
//! the cloud account it may act in, or only says what it would do (dry run). Every action, and every
//! dry-run action or hold worth knowing, goes in the activity log with its reason.
//!
//! What keeps it safe is not here but in the stores: a server is created only after a reservation under the
//! account's limit (`CloudStore::reserve`, a compare-and-set), so two control planes ticking at once, or the
//! autoscaler and a person, never pass the limit (`specs/tla/Autoscaler.tla`).

use std::future::Future;
use std::ops::ControlFlow;
use std::slice::from_ref;
use weft_domain::autoscale::decide;
use weft_domain::{
    Activity, CloudAccount, CloudKind, CloudServer, Headroom, HoldReason, NeedsPlan, Placement, Pool,
    Scaling, ScalingMode, ScalingPolicy, ServerCap, TeamId, explain,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, ComputeProvider, DeploymentStore,
    DeploymentStoreError, DomainStore, DomainStoreError, EdgeStore, Ids, JobQueue, JobQueueError, Machine,
    MetricStore, MetricStoreError, ProjectStore, ProjectStoreError, Sealer, ServerStore, ServerStoreError,
    SpreadStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
};

use crate::autoscale_moves::Did;
use crate::autoscale_reads::{PoolRows, is_old};
use crate::autoscale_turns::Turns;
use crate::autoscaling_words::would;
use crate::billing::PlanError;
use crate::clouds::{CloudError, Clouds};
use crate::moving::{MoveError, Moving, says_moved};
use crate::moving_for_memory::StillShort;
use crate::only_builds::KeptBuilds;
use crate::pool::{Waiting, pool_of};
use crate::pool_grown::Grown;
use crate::server_install::Release;
use crate::server_upkeep::{LookedAfter, destroyed, says_unfinished};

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
    #[error(transparent)]
    Metrics(#[from] MetricStoreError),
    #[error(transparent)]
    Deployments(#[from] DeploymentStoreError),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error(
        "{server} still runs {apps} app(s): drain it first with `weft servers drain {server}`, which moves them to \
         the team's other servers"
    )]
    RunsApps { server: String, apps: usize },
}

#[derive(Debug)]
pub struct Autoscaling<'a, Sv, Cl, Q, A, Pr, D, Me, Dp, X: ?Sized, I: ?Sized, C: ?Sized> {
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
    /// What each app did by the minute, which each server's load is read from (decision 0093).
    pub metrics: &'a Me,
    /// Revisions: which of a project's apps each one's minutes are.
    pub deployments: &'a Dp,
    /// Whether the team has a bucket, which a look goes by (`crate::only_builds`); `None` when that could not be read.
    pub bucket: Option<bool>,
    /// That bucket, which every move and spread asks for the app's build before it is booked.
    pub kept: &'a dyn KeptBuilds,
    /// Whether this control plane publishes Weft's names.
    pub published: bool,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: ScalingPolicy,
    /// Whether the team's plan lets it add a server (decision 0087), and the most it may hold if no plan is on, which
    /// the store counts again as it keeps one: always and any number, on a control plane that does not bill. What was read
    /// of it with the rows a look goes by stands before this.
    pub plan: Result<Option<ServerCap>, NeedsPlan>,
    /// The apps failed servers hold for want of a server fit for them, as the last failover pass left them (decision
    /// 0177): waiting for a server, as a waiting build is.
    pub stranded: &'a [Placement],
    /// The apps that found no server with the memory their next deploy needs, as the last pass of the moves loop left them:
    /// waiting for one too, where a new one helps.
    pub still_short: &'a [StillShort],
    /// When a look may ask the stores, of all that are under way.
    pub turns: &'a dyn Turns,
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + SpreadStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A>,
    Cl: TellsOfClouds<A>,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    pub(crate) fn cloud(&self) -> Clouds<'_, Cl, X, I, C> {
        Clouds { team: self.team, store: self.clouds, sealer: self.sealer, ids: self.ids, clock: self.clock }
    }

    pub(crate) fn moving(&self) -> Moving<'_, Sv, Pr, A, D, I, C> {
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

    /// One look at the team's servers, which it reads for itself; `bucket` says whether the team has one.
    pub async fn tick<'p, P: ComputeProvider + 'p>(
        &self,
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
        release: &Release<'_>,
    ) -> Result<LookedAfter, AutoscaleError> {
        let read =
            || PoolRows::read(self.clouds, self.servers, self.activity, self.clock, from_ref(self.team));
        self.tick_on(&read().await?, read, provider_for, release).await
    }

    /// One look at the team's servers, going by its part of `rows`, which may be many teams': the upkeep of every account,
    /// then the pool, in the one account it scales. What upkeep changed is read afresh, so the pool is weighed at the next
    /// look; what it could not do is said, and the pool weighed all the same. Old rows are read `again`, as the look
    /// begins and before the pool is weighed: the upkeep asks clouds, which may be slow.
    pub async fn tick_on<'p, P: ComputeProvider + 'p, F>(
        &self,
        rows: &PoolRows,
        again: impl Fn() -> F,
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
        release: &Release<'_>,
    ) -> Result<LookedAfter, AutoscaleError>
    where
        F: Future<Output = Result<PoolRows, AutoscaleError>>,
    {
        // Cut down here and nowhere else, so that no caller can hand a look another team's apps to add a server for.
        let again = || async {
            self.turns.comes().await;
            Ok(again().await?.of(self.team))
        };
        let rows = rows.of(self.team);
        if self.owes_upkeep(&rows) {
            self.turns.comes().await;
        }
        let rows = rows.fresh(self.clock, &again).await?;
        let mut unread = rows.bucket_unread(self.team);
        if rows.accounts.is_empty() {
            let wrote = self.tick_spreading(rows, &again, &mut unread).await?;
            return Ok(LookedAfter { wrote: Vec::from_iter(wrote), failed: Vec::from_iter(unread) });
        }
        // Nothing is done for a team whose plan nobody could read.
        rows.plan(self.team, self.plan).map(drop)?;
        let PoolRows { accounts, made, records, recent, .. } = &rows;
        let mut looked = self.upkeep(accounts, &provider_for, made, records, recent).await?;
        let scaled = |accounts: &[CloudAccount]| {
            let account = crate::new_server::scaled(accounts)?;
            Some((account.clone(), provider_for(account.kind)?))
        };
        if !looked.changed() && scaled(&rows.accounts).is_some() {
            let weighed = async {
                let mut rows = rows;
                for has_its_turn in [false, true] {
                    rows = rows.fresh(self.clock, &again).await?;
                    unread = rows.bucket_unread(self.team);
                    // Another one, or none, where a person changed that in the meantime.
                    let Some((account, provider)) = scaled(&rows.accounts) else { break };
                    rows.made.retain(|server| server.kind == account.kind);
                    let plan = rows.plan(self.team, self.plan)?;
                    let scaling = Self { plan, ..self.going_by(&rows) };
                    let by = (rows.clone(), has_its_turn);
                    if let ControlFlow::Break(entry) = scaling.scale(&account, provider, by, release).await? {
                        return Ok::<_, AutoscaleError>(entry);
                    }
                }
                Ok(None)
            };
            match weighed.await {
                Ok(entry) => looked.wrote.extend(entry),
                Err(error) => looked.failed.push(error.to_string()),
            }
        }
        looked.failed.extend(unread);
        Ok(looked)
    }

    /// This, knowing of the team's bucket what `rows` says: with one nobody could read, no app that hangs on it moves.
    pub(crate) fn going_by(&self, rows: &PoolRows) -> Self {
        Self { bucket: rows.bucket(self.team, self.bucket), ..*self }
    }

    /// One look, by `rows`, at the pool of the account it scales: the entry it wrote in the activity log, if it wrote one.
    /// It goes on, with nothing done, where those are old once its turn to act has come, unless it `has_its_turn` since
    /// before they were read.
    async fn scale<P: ComputeProvider>(
        &self,
        account: &CloudAccount,
        provider: &P,
        (mut rows, has_its_turn): (PoolRows, bool),
        release: &Release<'_>,
    ) -> Result<ControlFlow<Option<Activity>>, AutoscaleError> {
        let now = self.clock.now();
        let read_at = rows.read_at;
        let (projects, whereabouts) = self.located(rows.apps.take()).await?;
        let jobs = rows.waiting(self.jobs, &projects, now).await?;
        let edge = rows.edge(self.servers, self.team).await?;
        let stores = (self.metrics, self.deployments);
        let did = rows.did(stores, &self.policy, &projects, &whereabouts.placements, now).await?;
        let PoolRows { made, records, recent, .. } = rows;
        let grown = Grown { apps: self.still_short, arch: account.kind.arch() };
        let weigh = |new_server_mb| {
            let (stranded, grown) = (self.stranded, Some(grown));
            let waiting = Waiting { jobs: &jobs, projects: &projects, stranded, grown, new_server_mb };
            pool_of(account.max_servers, &made, &records, &whereabouts, edge.as_ref(), waiting, now)
        };
        let mut pool = weigh(None);
        // How large a new server is may take asking the provider, which only an app left without room is worth.
        if pool.waiting_mb > 0 {
            pool = weigh(self.cloud().new_server_mb(provider, account, &made, &records).await);
        }
        did.weigh(&mut pool, &records, &whereabouts, &projects, &self.policy);
        let last_action = recent.iter().find(|e| e.by == AUTOSCALER && e.done).map(|e| e.at);
        let (decision, on) = self.decided(decide, &pool, last_action, now).await?;
        let quiet = matches!(decision, Scaling::Hold(r) if r != HoldReason::AtMaxServers);
        if !quiet && !has_its_turn {
            self.turns.comes().await;
            if is_old(read_at, self.clock.now()) {
                return Ok(ControlFlow::Continue(()));
            }
        }
        let why = self.why(&decision, account, &on, pool).await?;
        let did = match account.scaling {
            ScalingMode::On => self.act(&decision, account, &on, &made, provider, release).await?,
            _ => Some(Did::ToTell(would(&decision, account.kind.as_str()), false)),
        };
        let (what, done) = match did.filter(|_| !quiet) {
            Some(Did::ToTell(what, done)) => (what, done),
            Some(Did::Told(entry)) => return Ok(ControlFlow::Break(Some(entry))),
            None => return Ok(ControlFlow::Break(None)),
        };
        // Mailed as well (decision 0100): a server added near or at the limit, and a hold at it.
        let kept = u32::try_from(made.len()).unwrap_or(u32::MAX).saturating_add(1);
        let alert = matches!(account.scaling, ScalingMode::On)
            && match decision {
                Scaling::Hold(_) => true,
                Scaling::ScaleOut => done && Headroom::of(kept, account.max_servers) != Headroom::Room,
                _ => false,
            };
        self.write(&recent, (what, why, done), alert).await.map(ControlFlow::Break)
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
    ) -> Result<Option<Did>, AutoscaleError> {
        let kind = account.kind.as_str();
        let did = match decision {
            Scaling::Hold(HoldReason::AtMaxServers) => Some((account.held(), false)),
            Scaling::Hold(_) => None,
            Scaling::Even { .. } => self.even(decision, pool).await?,
            Scaling::Spread { .. } | Scaling::EndSpread { .. } => self.spread_act(decision, pool).await?,
            Scaling::ScaleOut => match self.scale_out(account.kind, provider, release).await {
                Ok((server, _)) => {
                    let kept = u32::try_from(made.len()).unwrap_or(u32::MAX).saturating_add(1);
                    Some((account.added(server.id.as_str(), kept), true))
                }
                Err(CloudError::AtLimit { .. }) => None,
                // Written once, as a hold at the limit is: the next entry about it is the one that adds the server.
                Err(CloudError::NeedsPlan(why)) => {
                    Some((format!("held back from adding a server in {kind}: {why}"), false))
                }
                Err(error) => Some((format!("could not add a server in {kind}: {error}"), false)),
            },
            Scaling::Drain(_) | Scaling::Undrain(_) => {
                return self.stand_as(decision, pool, &explain(decision, &self.policy, pool)).await;
            }
            Scaling::Relieve { from, to, project, environment } => {
                self.relieve(from, to, project, *environment).await?
            }
            Scaling::Destroy(id) => {
                let Some(server) = made.iter().find(|m| &m.id == id) else { return Ok(None) };
                let cloud = self.cloud();
                let leave = async {
                    if !self.servers.retire(id).await? {
                        return Ok(None);
                    }
                    // What its provider says against it is said, and mailed, by the upkeep of the next look.
                    let gone = cloud.destroy_server(provider, server).await.is_ok();
                    Ok(Some(if gone { destroyed(server) } else { format!("retired {id}, to remove it") }))
                };
                match self.leaving(provider, server, leave).await {
                    Ok(left) => left.map(|what| (what, true)),
                    // The address came to it since the look began: the next one keeps it.
                    Err(AutoscaleError::Clouds(CloudError::InEdge { .. })) => None,
                    Err(AutoscaleError::Clouds(error)) => {
                        Some((format!("kept {id}, which runs no apps: {error}"), false))
                    }
                    Err(error) => return Err(error),
                }
            }
        };
        Ok(did.map(|(what, done)| Did::ToTell(what, done)))
    }

    /// One server more, within the team's plan as it stood at the start of the look and, counted as it is kept, now.
    async fn scale_out<P: ComputeProvider>(
        &self,
        kind: CloudKind,
        provider: &P,
        release: &Release<'_>,
    ) -> Result<(CloudServer, Machine), CloudError> {
        self.cloud().create_server(provider, kind, release, self.plan?).await
    }

    /// Writes an entry, unless it is a hold or a dry run that says what the pool's newest entry says already: a move's end is
    /// none, nor is what stands of one server.
    pub(crate) async fn write(
        &self,
        recent: &[Activity],
        (what, why, done): (String, String, bool),
        alert: bool,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let of_the_pool = |e: &&Activity| e.by == AUTOSCALER && !says_moved(e) && !says_unfinished(e);
        let newest = recent.iter().find(of_the_pool);
        if !done && newest.is_some_and(|e| !e.done && e.what == what) {
            return Ok(None);
        }
        self.enter(what, why, done, alert).await.map(Some)
    }

    /// Writes an entry in the team's log, mailed to those it told Weft to alert where `alert` says.
    pub(crate) async fn enter(
        &self,
        what: String,
        why: String,
        done: bool,
        alert: bool,
    ) -> Result<Activity, AutoscaleError> {
        let entry = Activity {
            team: self.team.clone(),
            at: self.clock.now(),
            by: AUTOSCALER.to_owned(),
            what,
            why,
            done,
        };
        if alert {
            self.activity.record_alert(entry.clone()).await.map_err(ActivityStoreError::from)?;
        } else {
            self.activity.record(entry.clone()).await?;
        }
        Ok(entry)
    }
}

#[cfg(test)]
#[path = "autoscaling_tests.rs"]
mod tests;
