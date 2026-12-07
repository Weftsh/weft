//! The autoscaler (PRD, "Autoscaling"; decision 0025): servers, not replicas. Each tick builds the pool from
//! what agents report and where apps are placed, lets `weft_domain::autoscale::decide` choose, and acts in
//! the cloud account it may act in, or only says what it would do (dry run). Every action, and every
//! dry-run action or hold worth knowing, goes in the activity log with its reason.
//!
//! What keeps it safe is not here but in the stores: a server is created only after a reservation under the
//! account's limit (`CloudStore::reserve`, a compare-and-set), so two control planes ticking at once, or the
//! autoscaler and a person, never pass the limit (`specs/tla/Autoscaler.tla`).

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::autoscale::decide;
use weft_domain::{
    Activity, CloudAccount, CloudKind, CloudServer, EnvTarget, Headroom, HoldReason, Job, MoveCause,
    NeedsPlan, Pool, Project, ProjectId, Scaling, ScalingMode, ScalingPolicy, ServerId, ServerRecord,
    Standing, TeamId, Timestamp, explain,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, CloudStore, ComputeProvider, DeploymentStore,
    DeploymentStoreError, DomainStore, DomainStoreError, EdgeStore, Ids, JobQueue, JobQueueError,
    MetricStore, MetricStoreError, MoveStore, ProjectStore, ProjectStoreError, Sealer, ServerStore,
    ServerStoreError,
};

use crate::clouds::{CloudError, Clouds};
use crate::edge::guarded;
use crate::moving::{MoveError, Moving};
use crate::placing::app_of;
use crate::pool::pool_of;
use crate::pool_load::{Minutes, add_loads, both_placed, window_start};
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
    #[error(transparent)]
    Metrics(#[from] MetricStoreError),
    #[error(transparent)]
    Deployments(#[from] DeploymentStoreError),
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
    /// Whether this control plane publishes Weft's names.
    pub published: bool,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: ScalingPolicy,
    /// Whether the team's plan lets it add a server (decision 0087): always, on a control plane that does not bill.
    pub plan: Result<(), NeedsPlan>,
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + EdgeStore,
    Cl: CloudStore,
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
            return self.write(&recent, note, false).await;
        }
        if let Some(note) = self.finish_retired(provider, &made, &records).await? {
            return self.write(&recent, note, false).await;
        }
        let projects = self.projects.list(self.team).await?;
        let waiting = self.waiting(&projects, now).await?;
        let whereabouts = self.moving().whereabouts().await?;
        let edge = self.servers.edge(self.team).await?;
        let mut pool = pool_of(&account, &made, &records, &whereabouts, edge.as_ref(), &waiting, now);
        let minutes = self.minutes(&projects, &whereabouts, now).await?;
        add_loads(&mut pool, &records, &whereabouts, &minutes, &self.policy, now);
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
        // Mailed as well (decision 0100): a server added near or at the limit, and a hold at it.
        let kept = u32::try_from(made.len()).unwrap_or(u32::MAX).saturating_add(1);
        let alert = matches!(account.scaling, ScalingMode::On)
            && match decision {
                Scaling::Hold(_) => true,
                Scaling::ScaleOut => done && Headroom::of(kept, account.max_servers) != Headroom::Room,
                _ => false,
            };
        self.write(&recent, (what, why, done), alert).await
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
            // Written once, as a hold at the limit is: the next entry about it is the one that adds the server.
            Scaling::ScaleOut if self.plan.is_err() => {
                let why = self.plan.as_ref().err().map(ToString::to_string).unwrap_or_default();
                Some((format!("held back from adding a server in {kind}: {why}"), false))
            }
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
            Scaling::Relieve { from, to, project, environment } => {
                self.relieve(from, to, project, *environment).await?
            }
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

    /// Moves an app off busy `from` to quiet `to` (decision 0093): what it did, or `None` when the store refused the
    /// booking because the pool changed since it was read.
    async fn relieve(
        &self,
        from: &ServerId,
        to: &ServerId,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> Result<Option<(String, bool)>, AutoscaleError> {
        let moving = self.moving();
        if moving.relieve(from, to, project, environment).await?.is_none() {
            return Ok(None);
        }
        let app = moving.app(project, environment).await?;
        Ok(Some((format!("moving {app} from {from} to {to}"), true)))
    }

    /// The team's minutes the autoscaler weighs (decision 0093): those of its apps placed on servers, over the window
    /// it reads, with the environment of each revision of a project whose production and previews are both placed.
    async fn minutes(
        &self,
        projects: &[Project],
        whereabouts: &Whereabouts,
        now: Timestamp,
    ) -> Result<Minutes, AutoscaleError> {
        let placed = |id: &ProjectId| whereabouts.placements.iter().any(|p| &p.project == id);
        let ours: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).filter(|id| placed(id)).collect();
        if ours.is_empty() {
            return Ok(Minutes::default());
        }
        let rows = self.metrics.read_projects(&ours, window_start(&self.policy, now)).await?;
        let mut environments = BTreeMap::new();
        for project in both_placed(&whereabouts.placements).iter().filter(|p| ours.contains(p)) {
            let revisions = self.deployments.revisions(project).await?;
            environments.extend(revisions.into_iter().map(|r| (r.id.to_string(), r.environment)));
        }
        let names = projects.iter().map(|p| (p.id.clone(), p.name.to_string())).collect();
        Ok(Minutes { rows, environments, names })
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
    async fn waiting(&self, projects: &[Project], now: Timestamp) -> Result<Vec<Job>, AutoscaleError> {
        let ours: BTreeSet<&ProjectId> = projects.iter().map(|project| &project.id).collect();
        let waiting = self.jobs.waiting(now).await?;
        Ok(waiting.into_iter().filter(|job| ours.contains(&&app_of(job).0)).collect())
    }

    /// Writes an entry, unless it is a hold or a dry run that says what the newest entry says already.
    async fn write(
        &self,
        recent: &[Activity],
        (what, why, done): (String, String, bool),
        alert: bool,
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
        if alert {
            self.activity.record_alert(entry.clone()).await.map_err(ActivityStoreError::from)?;
        } else {
            self.activity.record(entry.clone()).await?;
        }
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
        Scaling::Relieve { from, to, .. } => format!("would move an app off {from} to {to}"),
        Scaling::Hold(reason) => format!("would hold: {reason:?}"),
    }
}

#[cfg(test)]
#[path = "autoscaling_tests.rs"]
mod tests;
