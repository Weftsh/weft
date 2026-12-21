//! An offline server raises an alert while its apps keep their last state (PRD, "Servers and placement"; decision
//! 0074, `specs/tla/ServerOffline.tla`). Every control plane looks at every server every half minute with no lock
//! between them: a server whose agent has not called for a minute, and whose team was not told so, is told once, in
//! the team's activity log; once it calls again, the team is told once that it is back. The store decides who tells,
//! by a compare-and-set judged against the last call as it holds it. Nothing about the server's apps changes here.
//! What the entry says of them is what became of them (decision 0177): a server whose router still answers keeps
//! serving them; one whose router was not reached has had them started on the team's other servers by the failover
//! pass, or keeps them placed on it while no other server takes them, and the entry says why it was not reached.
//!
//! Alert mails wait for sustained quiet and respect planned upgrades, flap cooldown and edge coalescing (decision
//! 0196): the activity log still marks offline after a minute.

use weft_domain::failover::Unanswered;
use weft_domain::{
    Activity, OFFLINE_AFTER, OfflineApps, Placement, ServerId, ServerRecord, Tell, Timestamp, came_back,
    went_offline,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, EdgeStore, RolloutStore, ServerStore,
    ServerStoreError, UptimeProbe,
};

use crate::connection_alerts::{self, ConnectionAlertError};
use crate::failover::ask_router;

/// Who an offline server's entry in the activity log is from.
pub const WATCHER: &str = "weft";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OfflineError {
    #[error("servers cannot be looked at right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for OfflineError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ActivityStoreError> for OfflineError {
    fn from(error: ActivityStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ConnectionAlertError> for OfflineError {
    fn from(error: ConnectionAlertError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// What a team was told of one of its servers, as its activity log has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub server: ServerId,
    pub tell: Tell,
    pub entry: Activity,
}

#[derive(Debug)]
pub struct Offline<'a, S, A, U: ?Sized, C: ?Sized, R: ?Sized> {
    pub servers: &'a S,
    pub activity: &'a A,
    /// What asks an offline server's router from outside, as the failover pass asks it.
    pub probe: &'a U,
    pub clock: &'a C,
    /// The agent rollout: a server that took a release recently is under planned maintenance (decision 0196).
    pub rollouts: &'a R,
}

impl<S, A, U, C, R> Offline<'_, S, A, U, C, R>
where
    S: ServerStore + EdgeStore,
    A: ActivityStore + AlertStore,
    U: UptimeProbe + ?Sized,
    C: Clock + ?Sized,
    R: RolloutStore + ?Sized,
{
    /// One look at every server that is not retired: what each team was told, as written to its activity log.
    pub async fn look(&self) -> Result<Vec<Told>, OfflineError> {
        let now = self.clock.now();
        let mut told = Vec::new();
        for server in self.servers.fleet(Timestamp::from_millis(0)).await? {
            let Some(tell) = server.to_tell(now) else { continue };
            if let Some(entry) = self.tell(&server, tell, now).await? {
                told.push(Told { server: server.id, tell, entry });
            }
        }
        Ok(told)
    }

    /// What `server`'s team is told now, if the store makes the change: none when nothing changed, or another
    /// control plane told them first. The activity log is written at once; the alert mail is deferred or skipped
    /// per decision 0196.
    async fn tell(
        &self,
        server: &ServerRecord,
        tell: Tell,
        now: Timestamp,
    ) -> Result<Option<Activity>, OfflineError> {
        let cutoff = now.minus(OFFLINE_AFTER);
        match tell {
            Tell::WentOffline => {
                let apps = self.apps_of(server).await?;
                let Some(last) = self.servers.went_offline(&server.id, cutoff).await? else {
                    return Ok(None);
                };
                let (what, why) = went_offline(&server.id, last, now, apps);
                let entry = activity(server, now, what, why);
                self.activity.record(entry.clone()).await?;
                connection_alerts::enqueue_offline(
                    self.activity,
                    self.servers,
                    self.rollouts,
                    server,
                    &entry,
                    last,
                    now,
                )
                .await?;
                Ok(Some(entry))
            }
            Tell::CameBack => {
                let Some(since) = self.servers.came_back(&server.id, cutoff).await? else {
                    return Ok(None);
                };
                let (what, why) = came_back(&server.id, since, now);
                let entry = activity(server, now, what, why);
                self.activity.record(entry.clone()).await?;
                connection_alerts::enqueue_recovery(
                    self.activity,
                    self.servers,
                    self.rollouts,
                    server,
                    &entry,
                    since,
                    now,
                )
                .await?;
                Ok(Some(entry))
            }
        }
    }

    /// What became of `server`'s apps, now that it is offline: read before its team is told, so that what the entry
    /// says is never what failed to be read.
    async fn apps_of(&self, server: &ServerRecord) -> Result<OfflineApps, OfflineError> {
        let Err(unanswered) = ask_router(self.probe, server).await else { return Ok(OfflineApps::Serving) };
        Ok(not_reached(&self.servers.placements().await?, &server.id, unanswered))
    }
}

fn activity(server: &ServerRecord, now: Timestamp, what: String, why: String) -> Activity {
    Activity { team: server.team.clone(), at: now, by: WATCHER.to_owned(), what, why, done: true }
}

/// What became of the apps of `server`, its router not reached for `unanswered`: waiting on it while `placements`
/// still put one there, else started on the team's other servers.
pub(crate) fn not_reached(
    placements: &[Placement],
    server: &ServerId,
    unanswered: Unanswered,
) -> OfflineApps {
    match placements.iter().any(|p| &p.server == server) {
        true => OfflineApps::Waiting(unanswered),
        false => OfflineApps::StartedElsewhere(unanswered),
    }
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
