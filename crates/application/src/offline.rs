//! An offline server raises an alert while its apps keep their last state (PRD, "Servers and placement"; decision
//! 0074, `specs/tla/ServerOffline.tla`). Every control plane looks at every server every half minute with no lock
//! between them: a server whose agent has not called for a minute, and whose team was not told so, is told once, in
//! the team's activity log; once it calls again, the team is told once that it is back. The store decides who tells,
//! by a compare-and-set judged against the last call as it holds it. Nothing about the server's apps changes here.
//! What the entry says of them is what became of them (decision 0177): a server whose router still answers keeps
//! serving them; one whose router was not reached has had them started on the team's other servers by the failover
//! pass, or keeps them placed on it while no other server takes them, and the entry says why it was not reached.

use weft_domain::failover::Unanswered;
use weft_domain::{
    Activity, OFFLINE_AFTER, OfflineApps, Placement, ServerId, ServerRecord, Tell, Timestamp, came_back,
    went_offline,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, ServerStore, ServerStoreError, UptimeProbe,
};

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

/// What a team was told of one of its servers, as its activity log has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub server: ServerId,
    pub tell: Tell,
    pub entry: Activity,
}

#[derive(Debug)]
pub struct Offline<'a, S, A, U: ?Sized, C: ?Sized> {
    pub servers: &'a S,
    pub activity: &'a A,
    /// What asks an offline server's router from outside, as the failover pass asks it.
    pub probe: &'a U,
    pub clock: &'a C,
}

impl<S: ServerStore, A: ActivityStore + AlertStore, U: UptimeProbe + ?Sized, C: Clock + ?Sized>
    Offline<'_, S, A, U, C>
{
    /// One look at every server that is not retired: what each team was told, as written to its activity log.
    pub async fn look(&self) -> Result<Vec<Told>, OfflineError> {
        let now = self.clock.now();
        let mut told = Vec::new();
        for server in self.servers.fleet(Timestamp::from_millis(0)).await? {
            let Some(tell) = server.to_tell(now) else { continue };
            if let Some(entry) = self.tell(&server, tell, now).await? {
                self.activity.record_alert(entry.clone()).await.map_err(ActivityStoreError::from)?;
                told.push(Told { server: server.id, tell, entry });
            }
        }
        Ok(told)
    }

    /// What `server`'s team is told now, if the store makes the change: none when nothing changed, or another
    /// control plane told them first.
    async fn tell(
        &self,
        server: &ServerRecord,
        tell: Tell,
        now: Timestamp,
    ) -> Result<Option<Activity>, OfflineError> {
        let cutoff = now.minus(OFFLINE_AFTER);
        let words = match tell {
            Tell::WentOffline => {
                let apps = self.apps_of(server).await?;
                self.servers
                    .went_offline(&server.id, cutoff)
                    .await?
                    .map(|last| went_offline(&server.id, last, now, apps))
            }
            Tell::CameBack => self
                .servers
                .came_back(&server.id, cutoff)
                .await?
                .map(|since| came_back(&server.id, since, now)),
        };
        Ok(words.map(|(what, why)| Activity {
            team: server.team.clone(),
            at: now,
            by: WATCHER.to_owned(),
            what,
            why,
            done: true,
        }))
    }

    /// What became of `server`'s apps, now that it is offline: read before its team is told, so that what the entry
    /// says is never what failed to be read.
    async fn apps_of(&self, server: &ServerRecord) -> Result<OfflineApps, OfflineError> {
        let Err(unanswered) = ask_router(self.probe, server).await else { return Ok(OfflineApps::Serving) };
        Ok(not_reached(&self.servers.placements().await?, &server.id, unanswered))
    }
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
