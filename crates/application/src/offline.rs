//! An offline server raises an alert while its apps keep their last state (PRD, "Servers and placement"; decision
//! 0074, `specs/tla/ServerOffline.tla`). Every control plane looks at every server every half minute with no lock
//! between them: a server whose agent has not called for a minute, and whose team was not told so, is told once, in
//! the team's activity log; once it calls again, the team is told once that it is back. The store decides who tells,
//! by a compare-and-set judged against the last call as it holds it, kept with what they say. Nothing about the
//! server's apps changes here.
//! What the entry says of them is what became of them (decision 0177): a server whose router still answers keeps
//! serving them; one whose router was not reached has had them started on the team's other servers by the failover
//! pass, or keeps them placed on it while no other server takes them, and the entry says why it was not reached.
//!
//! Alert mails wait for sustained quiet and respect planned upgrades, flap cooldown and edge coalescing (decision
//! 0196): the activity log still marks offline after a minute.

use core::future::Future;

use weft_domain::failover::Unanswered;
use weft_domain::{
    Activity, OFFLINE_AFTER, OfflineApps, Placement, ServerId, ServerRecord, Tell, Timestamp, came_back,
    went_offline,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, EdgeStore, RolloutStore, ServerStore,
    ServerStoreError, TellsOfServers, UptimeProbe, Word,
};

use crate::connection_alerts::{self, ConnectionAlertError};
use crate::routers_asked::{MOST_ASKED, a_turn_each, ask_router};
use crate::together::together;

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

/// What one look came to.
#[derive(Debug, Default)]
pub struct Looked {
    pub told: Vec<Told>,
    /// Each server whose team could not be told just now, and why: the others were all the same.
    pub unfinished: Vec<String>,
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
    S: ServerStore + EdgeStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
    U: UptimeProbe + ?Sized,
    C: Clock + ?Sized,
    R: RolloutStore + ?Sized,
{
    /// One look at every server that is not retired: what each team was told, as written to its activity log. The
    /// routers of those gone offline are asked side by side, and each one's team is told, and `each` done with what it
    /// was, as its answer comes: no team waits for another's silent servers to be given up on.
    pub async fn look<G: Future<Output = Told>>(
        &self,
        each: impl Fn(Told) -> G,
    ) -> Result<Looked, OfflineError> {
        let now = self.clock.now();
        let fleet = self.servers.fleet(Timestamp::from_millis(0)).await?;
        let of = |wanted: Tell| fleet.iter().filter(move |s| s.to_tell(now) == Some(wanted));
        // One that is back is asked nothing, so those come first. Each ask is made before any is waited on: a closure
        // over a borrowed server, held across the wait, is not `Send`.
        let asks: Vec<_> = of(Tell::CameBack)
            .map(|server| (server, Tell::CameBack))
            .chain(a_turn_each(of(Tell::WentOffline)).into_iter().map(|server| (server, Tell::WentOffline)))
            .map(|(server, tell)| async move {
                match tell {
                    Tell::WentOffline => (server, Some(ask_router(self.probe, server).await)),
                    Tell::CameBack => (server, None),
                }
            })
            .collect();
        let each = &each;
        let told = together(MOST_ASKED, asks, |(server, answered)| async move {
            let (tell, entry) = match answered {
                Some(answered) => (Tell::WentOffline, self.offline(server, answered, now).await),
                None => (Tell::CameBack, self.back(server, now).await),
            };
            match entry {
                Ok(Some(entry)) => Ok(Some(each(Told { server: server.id.clone(), tell, entry }).await)),
                Ok(None) => Ok(None),
                Err(error) => Err(format!("{}: {error}", server.id)),
            }
        });
        let mut looked = Looked::default();
        for came_to in told.await {
            match came_to {
                Ok(told) => looked.told.extend(told),
                Err(unfinished) => looked.unfinished.push(unfinished),
            }
        }
        Ok(looked)
    }

    /// What `server`'s team is told of it going offline, if the store makes the change: none when nothing changed, or
    /// another control plane told them first. The word is made ready first and kept with the change, both or neither: a
    /// store that fails on the way leaves the server as it was, for the next look to tell of. The alert mail is deferred
    /// or skipped per decision 0196.
    async fn offline(
        &self,
        server: &ServerRecord,
        answered: Result<(), Unanswered>,
        now: Timestamp,
    ) -> Result<Option<Activity>, OfflineError> {
        // Read before its team is told, so that what the entry says of its apps is never what failed to be read.
        let apps = match answered {
            Ok(()) => OfflineApps::Serving,
            Err(unanswered) => {
                not_reached(&self.servers.placements_in(&server.team).await?, &server.id, unanswered)
            }
        };
        let (servers, activity, rollouts) = (self.servers, self.activity, self.rollouts);
        let last = server.last_seen;
        let (what, why) = went_offline(&server.id, last, now, apps);
        let entry = entry(server, now, what, why);
        let mail =
            connection_alerts::offline_mail(activity, servers, rollouts, server, &entry, last, now).await?;
        let word = Word { entry, mail };
        let told = servers.went_offline(activity, &server.id, last, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// The same, of it coming back.
    async fn back(&self, server: &ServerRecord, now: Timestamp) -> Result<Option<Activity>, OfflineError> {
        let Some(since) = server.offline_since else { return Ok(None) };
        let (servers, activity, rollouts) = (self.servers, self.activity, self.rollouts);
        let (what, why) = came_back(&server.id, since, now);
        let entry = entry(server, now, what, why);
        let mail = connection_alerts::recovery_mail(servers, rollouts, server, &entry, since, now).await?;
        let word = Word { entry, mail };
        let told = servers.came_back(activity, &server.id, since, now.minus(OFFLINE_AFTER), &word).await?;
        Ok(told.then_some(word.entry))
    }
}

fn entry(server: &ServerRecord, now: Timestamp, what: String, why: String) -> Activity {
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
