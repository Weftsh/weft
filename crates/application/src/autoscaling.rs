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
use weft_domain::{
    Activity, CloudAccount, CloudServer, Connection, EnvTarget, HoldReason, Job, Need, Placement, Pool,
    PoolServer, PoolState, ProjectId, Scaling, ScalingMode, ScalingPolicy, ServerRecord, Timestamp,
    capacities, explain, place,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, Clock, CloudStore, ComputeProvider, Ids, JobQueue, JobQueueError,
    Sealer, ServerStore, ServerStoreError,
};

use crate::clouds::{CloudError, Clouds};
use crate::placing::app_of;
use crate::server_install::Release;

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
}

#[derive(Debug)]
pub struct Autoscaling<'a, Sv, Cl, Q, A, X: ?Sized, I: ?Sized, C: ?Sized> {
    pub servers: &'a Sv,
    pub clouds: &'a Cl,
    pub jobs: &'a Q,
    pub activity: &'a A,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: ScalingPolicy,
    pub production_branch: &'a str,
}

impl<Sv, Cl, Q, A, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, X, I, C>
where
    Sv: ServerStore,
    Cl: CloudStore,
    Q: JobQueue,
    A: ActivityStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    fn cloud(&self) -> Clouds<'_, Cl, X, I, C> {
        Clouds { store: self.clouds, sealer: self.sealer, ids: self.ids, clock: self.clock }
    }

    /// One look at the pool and what came of it: the entry it wrote in the activity log, if it wrote one.
    pub async fn tick<'p, P: ComputeProvider + 'p>(
        &self,
        provider_for: impl Fn(weft_domain::CloudKind) -> Option<&'p P>,
        release: &Release<'_>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let accounts = self.clouds.accounts().await.map_err(CloudError::from)?;
        let Some(account) = accounts.into_iter().find(|a| a.scaling != ScalingMode::Off) else {
            return Ok(None);
        };
        let now = self.clock.now();
        let made: Vec<CloudServer> = self
            .clouds
            .servers()
            .await
            .map_err(CloudError::from)?
            .into_iter()
            .filter(|s| s.kind == account.kind)
            .collect();
        let records = self.servers.list().await?;
        let placements = self.servers.placements().await?;
        let waiting = self.jobs.waiting(now).await?;
        let pool = pool_of(&account, &made, &records, &placements, &waiting, self.production_branch, now);
        let recent = self.activity.recent(50).await?;
        let last_action = recent.iter().find(|e| e.by == AUTOSCALER && e.done).map(|e| e.at);
        let decision = decide(&self.policy, &pool, last_action, now);
        let why = explain(&decision, &self.policy, &pool);
        let kind = account.kind.as_str();
        let (what, done) = match (&decision, account.scaling) {
            (Scaling::Hold(HoldReason::AtMaxServers), _) => {
                (format!("held at the limit of {} servers in {kind}", account.max_servers), false)
            }
            (Scaling::Hold(_), _) => return Ok(None),
            (Scaling::ScaleOut, ScalingMode::On) => {
                let Some(provider) = provider_for(account.kind) else { return Ok(None) };
                match self.cloud().create_server(provider, account.kind, release).await {
                    Ok((server, _)) => (format!("added {} in {kind}", server.id), true),
                    // Another control plane, or a person, took the last place first: nothing to say.
                    Err(CloudError::AtLimit { .. }) => return Ok(None),
                    Err(error) => (format!("could not add a server in {kind}: {error}"), false),
                }
            }
            (other, ScalingMode::On) => (format!("{}: scaling in is not on yet", would(other, kind)), false),
            (other, _) => (would(other, kind), false),
        };
        let newest = recent.iter().find(|e| e.by == AUTOSCALER);
        if !done && newest.is_some_and(|e| !e.done && e.what == what) {
            return Ok(None);
        }
        let entry = Activity { at: now, by: AUTOSCALER.to_owned(), what, why, done };
        self.activity.record(entry.clone()).await?;
        Ok(Some(entry))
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

/// The pool as the autoscaler sees it in `account`: online servers with what their apps set aside, and the
/// servers Weft made there that have not called in yet. Only those Weft made may be removed, and only they
/// count against the account's limit.
pub fn pool_of(
    account: &CloudAccount,
    made: &[CloudServer],
    records: &[ServerRecord],
    placements: &[Placement],
    waiting: &[Job],
    production_branch: &str,
    now: Timestamp,
) -> Pool {
    let online: Vec<ServerRecord> =
        records.iter().filter(|r| r.connection(now) == Connection::Online).cloned().collect();
    let room = capacities(&online, placements, None, now);
    let mut servers: Vec<PoolServer> = room
        .iter()
        .map(|c| PoolServer {
            id: c.id.clone(),
            state: PoolState::Active,
            removable: made.iter().any(|m| m.id == c.id),
            memory_total_mb: c.memory_total_mb,
            memory_reserved_mb: c.memory_reserved_mb,
            apps: u32::try_from(placements.iter().filter(|p| p.server == c.id).count()).unwrap_or(u32::MAX),
        })
        .collect();
    let called = |m: &&CloudServer| records.iter().any(|r| r.id == m.id);
    servers.extend(made.iter().filter(|m| !called(m)).map(|m| PoolServer {
        id: m.id.clone(),
        state: PoolState::Provisioning,
        removable: true,
        memory_total_mb: 0,
        memory_reserved_mb: 0,
        apps: 0,
    }));
    let fixed = servers.iter().filter(|s| !s.removable).count();
    let gone_quiet = made.iter().filter(|m| !servers.iter().any(|s| s.id == m.id)).count();
    // `decide` compares the whole pool with the limit; the account's limit is on the servers Weft made.
    let limit = (account.max_servers as usize + fixed).saturating_sub(gone_quiet);
    let mut unplaceable: BTreeSet<(ProjectId, EnvTarget)> = BTreeSet::new();
    for app in waiting.iter().map(|job| app_of(job, production_branch)) {
        let placed = placements.iter().any(|p| p.project == app.0 && p.environment == app.1);
        if !placed && place(&Need::for_environment(app.1), &room).is_err() {
            unplaceable.insert(app);
        }
    }
    let waiting_mb =
        unplaceable.iter().map(|(_, environment)| Need::for_environment(*environment).memory_mb).sum();
    Pool { servers, waiting_mb, max_servers: u32::try_from(limit).unwrap_or(u32::MAX) }
}

#[cfg(test)]
#[path = "autoscaling_tests.rs"]
mod tests;
