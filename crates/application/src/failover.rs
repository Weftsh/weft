//! A failed server's apps started on its team's other servers (decision 0177, `specs/tla/ServerFailover.tla`). Every
//! control plane passes every ten seconds, after its first minute, with no lock between them: a server whose agent
//! has been quiet half a minute, and whose router does not answer from outside, has failed. The moves booked or
//! staged that leave or take it are cancelled, since neither end can finish them, and each app placed on it goes
//! where placement would put it, by the store's compare-and-set (`MoveStore::fail_over`), judged as the store holds
//! things then. A move that had switched an app onto it ends in that same compare-and-set, and is told before the
//! app. Each of these steps is saved with its entry, or not at all (`specs/tla/StepTold.tla`): what cannot be told
//! waits for the next pass. An app with nowhere to go stays, waiting for a server. The spreads on it are dropped first,
//! in a step of the store's own: they answer nothing, so they leave nothing (decision 0178). What holds it that the store
//! cannot read is on no list, so the store ends it in a step of its own too (`MoveStore::end_unread`). A production with
//! a serving spread elsewhere is made at home there, where it already serves, and the spread ends in the same
//! compare-and-set.
//! A pass whose own move took tells the team the server went offline, by the store's compare-and-set
//! (`TellsOfServers::failed`), and mails it as the offline look does: a server back within the minute is otherwise never
//! told (`specs/tla/ServerOffline.tla`, `FailureTold`). It is told back once its agent calls again.
//!
//! The quiet servers' routers are asked side by side, and each one's answer is acted on as it comes: asked in turn, or
//! waited for all together, one team's silent servers hold off every other team's failed one. One server that cannot be
//! seen through ends its own part of the pass and no other's.

use core::future::Future;
use std::collections::BTreeMap;

use weft_domain::failover::{self, Failover, Unanswered};
use weft_domain::{
    Activity, EnvTarget, Move, MoveEvent, NoPlacement, Placement, Project, ProjectId, ServerId, ServerRecord,
    Spread, SpreadPhase, TeamId, Timestamp, points_by_address, went_offline,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, DomainStore, DomainStoreError, EdgeStore, FailedApp, Mail, MoveStore,
    ProjectStore, ProjectStoreError, RolloutStore, ServerStore, ServerStoreError, TellsOfMoves,
    TellsOfServers, TellsOfSpreads, UptimeProbe, Word,
};

use crate::connection_alerts::{self, ConnectionAlertError};
use crate::less_memory::less_memory;
use crate::moving::in_words;
use crate::moving_words::repoint;
use crate::offline::{WATCHER, not_reached};
use crate::routers_asked::{MOST_ASKED, a_turn_each, ask_router};
use crate::together::together;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FailoverError {
    #[error("failed servers cannot be looked at right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for FailoverError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ProjectStoreError> for FailoverError {
    fn from(error: ProjectStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<DomainStoreError> for FailoverError {
    fn from(error: DomainStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ConnectionAlertError> for FailoverError {
    fn from(error: ConnectionAlertError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// What one pass did with a server it found failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedOver {
    pub server: ServerId,
    pub team: TeamId,
    /// Each app this control plane started elsewhere, and where: another's compare-and-set may have taken the rest.
    pub moved: Vec<(Placement, ServerId)>,
    /// Each app left on it for want of a server fit for it, and why.
    pub stayed: Vec<(Placement, NoPlacement)>,
    /// Each spread this control plane dropped from it.
    pub dropped: Vec<Spread>,
    /// What this control plane told the team of the server going offline, as an alert: only when its own move took
    /// and no look or other pass told them first.
    pub told: Option<Activity>,
    /// Why the rest of it is left to the next pass, when something it needed could not be read or written: the other
    /// failed servers of this pass are seen to all the same.
    pub unfinished: Option<String>,
}

#[derive(Debug)]
pub struct FailingOver<'a, S: ?Sized, P: ?Sized, A: ?Sized, D: ?Sized, U: ?Sized, C: ?Sized, R: ?Sized> {
    pub servers: &'a S,
    pub projects: &'a P,
    pub activity: &'a A,
    /// Custom domains: a production one reaches by an address is told which record to point where (decision 0071).
    pub domains: &'a D,
    /// Whether this control plane publishes Weft's names, so a domain under its zone follows production by a CNAME.
    pub published: bool,
    /// What asks a quiet server's router from outside, as a visitor's request would come.
    pub probe: &'a U,
    pub clock: &'a C,
    /// When this control plane started: it fails nothing over in its first minute (`failover::FAILOVER_GRACE`).
    pub started: Timestamp,
    /// The agent rollout: planned upgrades suppress connection alert mails (decision 0196).
    pub rollouts: &'a R,
}

impl<S, P, A, D, U, C, R> FailingOver<'_, S, P, A, D, U, C, R>
where
    S: ServerStore + MoveStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + AlertStore + ?Sized,
    D: DomainStore + ?Sized,
    U: UptimeProbe + ?Sized,
    C: Clock + ?Sized,
    R: RolloutStore + ?Sized,
{
    /// One pass over every server that is not retired: each that has failed, and holds an app, a spread or a move that
    /// holds room, has its spreads dropped, its moves cancelled and its apps started elsewhere, and `each` is done with
    /// it then and there: its team's other servers are to hear of it now, not once every other team's have been asked.
    pub async fn pass<G: Future<Output = FailedOver>>(
        &self,
        each: impl Fn(FailedOver) -> G,
    ) -> Result<Vec<FailedOver>, FailoverError> {
        let now = self.clock.now();
        if failover::in_grace(self.started, now) {
            return Ok(Vec::new());
        }
        let fleet = self.servers.fleet(Timestamp::from_millis(0)).await?;
        let quiet: Vec<&ServerRecord> = fleet.iter().filter(|s| failover::quiet(s, now)).collect();
        if quiet.is_empty() {
            return Ok(Vec::new());
        }
        // ast-grep-ignore: every-teams-rows-for-one -- the pass looks at the quiet servers of every team.
        let spreads = self.servers.spreads().await?;
        // ast-grep-ignore: every-teams-rows-for-one -- the same pass, and the moves with them.
        let (placements, moves) = (self.servers.placements().await?, self.servers.moving().await?);
        let ids: Vec<ServerId> = quiet.iter().map(|server| server.id.clone()).collect();
        let unread = &self.servers.unread_on(&ids).await?;
        let holds = |server: &ServerRecord| {
            placements.iter().any(|p| p.server == server.id)
                || moves.iter().any(|m| m.phase.holds_room() && m.touches(&server.id))
                || spreads.iter().any(|s| s.server == server.id)
                || unread.contains(&server.id)
        };
        let holding: Vec<&ServerRecord> = quiet.into_iter().filter(|server| holds(server)).collect();
        // Made before any is waited on: a closure over a borrowed server, held across the wait, is not `Send`.
        let asks: Vec<_> = a_turn_each(holding)
            .into_iter()
            .map(|server| async move { (server, ask_router(self.probe, server).await) })
            .collect();
        let (fleet, each) = (&fleet, &each);
        let passed = together(MOST_ASKED, asks, |(server, answered)| async move {
            match answered {
                Ok(()) => None,
                Err(unanswered) => {
                    let unread = unread.contains(&server.id);
                    Some(each(self.see_to(server, unread, fleet, now, &unanswered).await).await)
                }
            }
        });
        Ok(passed.await.into_iter().flatten().collect())
    }

    /// Fails `server` over, whatever part of it could be, what is `unread` on it first: what became of it, and why the
    /// rest is left.
    async fn see_to(
        &self,
        server: &ServerRecord,
        unread: bool,
        fleet: &[ServerRecord],
        now: Timestamp,
        unanswered: &Unanswered,
    ) -> FailedOver {
        let mut done = FailedOver {
            server: server.id.clone(),
            team: server.team.clone(),
            moved: Vec::new(),
            stayed: Vec::new(),
            dropped: Vec::new(),
            told: None,
            unfinished: None,
        };
        if let Err(error) = self.fail_over(server, unread, fleet, now, unanswered, &mut done).await {
            done.unfinished = Some(error.to_string());
        }
        done
    }

    /// Fails `failed` over, keeping in `done` what became of its apps as it goes.
    async fn fail_over(
        &self,
        failed: &ServerRecord,
        unread: bool,
        fleet: &[ServerRecord],
        now: Timestamp,
        unanswered: &Unanswered,
        done: &mut FailedOver,
    ) -> Result<(), FailoverError> {
        let projects = self.projects.list(&failed.team).await?;
        let why = why_failed(failed, now, unanswered);
        done.dropped = self.drop_spreads(failed, now, &projects, &why).await?;
        let cancelled = format!("{} failed: {why}", failed.id);
        if unread {
            self.servers.end_unread(&failed.id, failover::cutoff(now), now, &cancelled).await?;
        }
        let stuck = self.servers.moving_in(&failed.team).await?;
        for moving in stuck.iter().filter(|m| m.phase.holds_room() && m.touches(&failed.id)) {
            let word = self.stopped(&failed.team, &projects, moving, &cancelled);
            let (event, why) = (MoveEvent::Cancel, Some(cancelled.as_str()));
            // conditional-write-dropped: who took a step of it first told of that one, and the moves are read again below.
            self.servers.advance_telling(self.activity, &moving.id, event, now, why, &word).await?;
        }
        let spreads = self.servers.spreads_in(&failed.team).await?;
        let (placements, moves) =
            (self.servers.placements_in(&failed.team).await?, self.servers.moving_in(&failed.team).await?);
        for step in failover::plan(failed, fleet, &placements, &moves, &spreads, now) {
            match step {
                Failover::Move { app, to, memory_mb } => {
                    let caught = moves.iter().find(|m| caught_by(m, &app));
                    // A spread left over from before its project was private runs nothing (decision 0167).
                    let open = projects.iter().any(|p| p.id == app.project && !p.access.private);
                    let serving = open && spreads.iter().any(|s| serves(s, &app, &to));
                    let cutoff = failover::cutoff(now);
                    let again = Again { app: &app, to: &to, memory_mb, serving };
                    let stopped = caught
                        .map(|moving| (moving, self.stopped(&failed.team, &projects, moving, &cancelled)));
                    let ended = stopped.as_ref().map(|(moving, word)| (&moving.id, word));
                    let word = self.started_again(failed, again, fleet, &projects, &why).await?;
                    let step = FailedApp { app: &app, to: &to, memory_mb, cutoff, now, why: &cancelled };
                    if self.servers.fail_over_telling(self.activity, step, &word, ended).await? {
                        done.moved.push((app, to));
                    }
                }
                Failover::Stay { app, why } => done.stayed.push((app, why)),
            }
        }
        if !done.moved.is_empty() || !done.dropped.is_empty() {
            done.told = self.tell_offline(failed, now, unanswered).await?;
        }
        Ok(())
    }

    /// The team told now that `failed` went offline, when the store marks it so as last seen when judged failed: none
    /// when a look or another pass told them first, whatever its agent has done since. Kept with that mark, both or
    /// neither; the alert mail is deferred as the offline look's is (decisions 0100 and 0196).
    async fn tell_offline(
        &self,
        failed: &ServerRecord,
        now: Timestamp,
        unanswered: &Unanswered,
    ) -> Result<Option<Activity>, FailoverError> {
        if failed.offline_since.is_some() {
            return Ok(None);
        }
        let (servers, activity, rollouts, last) =
            (self.servers, self.activity, self.rollouts, failed.last_seen);
        let apps = not_reached(&servers.placements_in(&failed.team).await?, &failed.id, unanswered.clone());
        let (what, why) = went_offline(&failed.id, last, now, apps);
        let entry =
            Activity { team: failed.team.clone(), at: now, by: WATCHER.to_owned(), what, why, done: true };
        let mail =
            connection_alerts::offline_mail(activity, servers, rollouts, failed, &entry, last, now).await?;
        let word = Word { entry, mail };
        let told = servers.failed(activity, &failed.id, last, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// Each spread on `failed` dropped, with an entry for each, by one step of the store's own that makes all of it or
    /// nothing (`specs/tla/StepTold.tla`): it answers nothing now, so nothing reaches it to leave. None when another
    /// control plane dropped them first.
    async fn drop_spreads(
        &self,
        failed: &ServerRecord,
        now: Timestamp,
        projects: &[Project],
        why: &str,
    ) -> Result<Vec<Spread>, FailoverError> {
        let spreads = self.servers.spreads_in(&failed.team).await?;
        let on = spreads.into_iter().filter(|s| s.server == failed.id);
        let words: BTreeMap<ProjectId, Word> = on
            .map(|spread| {
                let app = in_words(projects, &spread.project, EnvTarget::Production);
                let what = format!("stopped serving {app} from {}: it stopped answering", failed.id);
                (spread.project, self.word(&failed.team, what, why.to_owned()))
            })
            .collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let cutoff = failover::cutoff(now);
        Ok(self.servers.drop_on_telling(self.activity, &failed.id, cutoff, &words).await?)
    }

    /// The word for an app started again elsewhere, made before it is: why its server failed and, for a production, each
    /// custom domain that reaches it by an address and the record its owner now points at its new server.
    async fn started_again(
        &self,
        failed: &ServerRecord,
        again: Again<'_>,
        fleet: &[ServerRecord],
        projects: &[Project],
        why: &str,
    ) -> Result<Word, FailoverError> {
        let Again { app, to, memory_mb, serving } = again;
        let words = in_words(projects, &app.project, app.environment);
        let what = if serving {
            format!("kept {words} serving on {to}, its home now: {} stopped answering", failed.id)
        } else {
            format!("started {words} again on {to}: {} stopped answering", failed.id)
        };
        let target = fleet.iter().find(|s| &s.id == to);
        let mut detail = vec![why.to_owned()];
        if app.environment == EnvTarget::Production {
            let address = target.and_then(|s| s.address);
            let domains = self.domains.list(&app.project).await?;
            let by_address = domains.iter().filter(|d| points_by_address(d, self.published));
            detail.extend(by_address.map(|domain| repoint(domain, to, address)));
        }
        detail.extend(target.and_then(|s| less_memory(app.memory_mb, memory_mb, s)));
        Ok(self.word(&failed.team, what, detail.join("; ")))
    }

    /// The word for a move the failover stops, booked or staged, or ended after its switch: why, in `cancelled`.
    fn stopped(&self, team: &TeamId, projects: &[Project], moving: &Move, cancelled: &str) -> Word {
        let app = in_words(projects, &moving.project, moving.environment);
        let what = format!("stopped moving {app} from {} to {}", moving.from, moving.to);
        self.word(team, what, cancelled.to_owned())
    }

    fn word(&self, team: &TeamId, what: String, why: String) -> Word {
        let (at, by) = (self.clock.now(), WATCHER.to_owned());
        Word { entry: Activity { team: team.clone(), at, by, what, why, done: true }, mail: Mail::None }
    }
}

/// An app the failover started elsewhere: where, with how much memory, and whether a spread of it served there already.
#[derive(Debug, Clone, Copy)]
struct Again<'a> {
    app: &'a Placement,
    to: &'a ServerId,
    memory_mb: u64,
    serving: bool,
}

/// Whether `spread` is `app`'s production serving on `to`, which a failover there makes its home.
fn serves(spread: &Spread, app: &Placement, to: &ServerId) -> bool {
    app.environment == EnvTarget::Production
        && spread.project == app.project
        && &spread.server == to
        && spread.phase == SpreadPhase::Serving
}

/// Whether `moving` had switched `app` onto the server it is placed on, so that its failover there ends it.
fn caught_by(moving: &Move, app: &Placement) -> bool {
    moving.of(app) && moving.to == app.server && moving.phase.after(MoveEvent::Fail).is_some()
}

/// Why `failed` counts as failed at `now`, in words, its router not reached for `unanswered`.
fn why_failed(failed: &ServerRecord, now: Timestamp, unanswered: &Unanswered) -> String {
    let quiet = now.since(failed.last_seen).as_secs();
    match unanswered {
        Unanswered::NoAddress => {
            format!("its agent has not called for {quiet} s, and {}", unanswered.reason())
        }
        Unanswered::Failed(why) => {
            format!("its agent has not called for {quiet} s and its router was not reached: {why}")
        }
    }
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
