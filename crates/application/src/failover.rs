//! A failed server's apps started on its team's other servers (decision 0177, `specs/tla/ServerFailover.tla`). Every
//! control plane passes every ten seconds, after its first minute, with no lock between them: a server whose agent
//! has been quiet half a minute, and whose router does not answer from outside, has failed. The moves booked or
//! staged that leave or take it are cancelled, since neither end can finish them, and each app placed on it goes
//! where placement would put it, by the store's compare-and-set (`MoveStore::fail_over`), judged as the store holds
//! things then. A move that had switched an app onto it ends in that same compare-and-set, and is told before the
//! app. Each step is written with its entries, all of it or nothing (`TellsOfThePool`): one the team could not be told
//! of is left for the next pass. An app with nowhere to go stays, waiting for a server. The spreads on it are dropped first, in a step of the
//! store's own: they answer nothing, so they leave nothing (decision 0178). A production with a serving spread
//! elsewhere is made at home there, where it already serves, and the spread ends in the same compare-and-set.
//! A pass whose own move took tells the team the server went offline, by the store's compare-and-set
//! (`TellsOfServers::failed`), and mails it as the offline look does: a server back within the minute is otherwise never
//! told (`specs/tla/ServerOffline.tla`, `FailureTold`). It is told back once its agent calls again.
//!
//! The quiet servers' routers are asked side by side: asked in turn, thirty silent ones held every other team's failed
//! server off for five minutes. One server that cannot be seen through ends its own part of the pass and no other's.

use core::net::IpAddr;
use std::collections::BTreeMap;

use weft_domain::failover::{self, Failover, Unanswered};
use weft_domain::{
    Activity, EnvTarget, Found, Move, NoPlacement, Placement, Project, ServerId, ServerRecord, Spread,
    SpreadPhase, TeamId, Timestamp, points_by_address, went_offline,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, DomainStore, DomainStoreError, EdgeStore, PoolStep,
    ProjectStore, ProjectStoreError, RolloutStore, ServerStoreError, Stepped, TellsOfServers, TellsOfThePool,
    UptimeProbe, Word,
};

use crate::connection_alerts::{self, ConnectionAlertError};
use crate::moving::in_words;
use crate::moving_words::repoint;
use crate::offline::{WATCHER, not_reached};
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

impl From<ActivityStoreError> for FailoverError {
    fn from(error: ActivityStoreError) -> Self {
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
    S: TellsOfThePool<A> + EdgeStore + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + AlertStore + ?Sized,
    D: DomainStore + ?Sized,
    U: UptimeProbe + ?Sized,
    C: Clock + ?Sized,
    R: RolloutStore + ?Sized,
{
    /// One pass over every server that is not retired: each that has failed, and holds an app, a spread or a move that
    /// holds room, has its spreads dropped, its moves cancelled and its apps started elsewhere.
    pub async fn pass(&self) -> Result<Vec<FailedOver>, FailoverError> {
        let now = self.clock.now();
        if failover::in_grace(self.started, now) {
            return Ok(Vec::new());
        }
        let fleet = self.servers.fleet(Timestamp::from_millis(0)).await?;
        let quiet: Vec<&ServerRecord> = fleet.iter().filter(|s| failover::quiet(s, now)).collect();
        if quiet.is_empty() {
            return Ok(Vec::new());
        }
        let spreads = self.servers.spreads().await?;
        let (placements, moves) = (self.servers.placements().await?, self.servers.moving().await?);
        let holds = |server: &ServerRecord| {
            placements.iter().any(|p| p.server == server.id)
                || moves.iter().any(|m| m.phase.holds_room() && m.touches(&server.id))
                || spreads.iter().any(|s| s.server == server.id)
        };
        let holding: Vec<&ServerRecord> = quiet.into_iter().filter(|server| holds(server)).collect();
        let mut passed = Vec::new();
        for (server, answered) in ask_routers(self.probe, holding).await {
            let Err(unanswered) = answered else { continue };
            let mut done = FailedOver {
                server: server.id.clone(),
                team: server.team.clone(),
                moved: Vec::new(),
                stayed: Vec::new(),
                dropped: Vec::new(),
                told: None,
                unfinished: None,
            };
            if let Err(error) = self.fail_over(server, &fleet, now, &unanswered, &mut done).await {
                done.unfinished = Some(error.to_string());
            }
            passed.push(done);
        }
        Ok(passed)
    }

    /// Fails `failed` over, keeping in `done` what became of its apps as it goes.
    async fn fail_over(
        &self,
        failed: &ServerRecord,
        fleet: &[ServerRecord],
        now: Timestamp,
        unanswered: &Unanswered,
        done: &mut FailedOver,
    ) -> Result<(), FailoverError> {
        let projects = self.projects.list(&failed.team).await?;
        let why = why_failed(failed, now, unanswered);
        done.dropped = self.drop_spreads(failed, now, &projects, &why).await?;
        let stuck = self.servers.moving().await?;
        let cancelled = format!("{} failed: {why}", failed.id);
        for moving in stuck.iter().filter(|m| m.phase.holds_room() && m.touches(&failed.id)) {
            let cancel = PoolStep::Cancel { id: &moving.id, now, why: Some(&cancelled), undrain: None };
            self.take(&failed.team, cancel, |_| vec![stopped(&projects, moving, &cancelled)]).await?;
        }
        let spreads = self.servers.spreads().await?;
        let (placements, moves) = (self.servers.placements().await?, self.servers.moving().await?);
        for step in failover::plan(failed, fleet, &placements, &moves, &spreads, now) {
            match step {
                Failover::Move { app, to } => {
                    // A spread left over from before its project was private runs nothing (decision 0167).
                    let open = projects.iter().any(|p| p.id == app.project && !p.access.private);
                    let serving = open && spreads.iter().any(|s| serves(s, &app, &to));
                    let again = Again { app: &app, to: &to, serving };
                    let again = self.started_again(failed, again, fleet, &projects, &why).await?;
                    let says = |stepped: &Stepped| {
                        let caught =
                            stepped.caught.iter().map(|moving| stopped(&projects, moving, &cancelled));
                        caught.chain([again.clone()]).collect()
                    };
                    let (cutoff, why) = (failover::cutoff(now), cancelled.as_str());
                    let over = PoolStep::FailOver { app: &app, to: &to, cutoff, now, why };
                    if self.take(&failed.team, over, says).await?.is_some() {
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
        let apps = not_reached(&servers.placements().await?, &failed.id, unanswered.clone());
        let (what, why) = went_offline(&failed.id, last, now, apps);
        let entry =
            Activity { team: failed.team.clone(), at: now, by: WATCHER.to_owned(), what, why, done: true };
        let mail =
            connection_alerts::offline_mail(activity, servers, rollouts, failed, &entry, last, now).await?;
        let word = Word { entry, mail };
        let told = servers.failed(activity, &failed.id, last, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// Each spread on `failed` dropped, by the store's own step, with an entry for each: it answers nothing now, so
    /// nothing reaches it to leave. None when another control plane dropped them first.
    async fn drop_spreads(
        &self,
        failed: &ServerRecord,
        now: Timestamp,
        projects: &[Project],
        why: &str,
    ) -> Result<Vec<Spread>, FailoverError> {
        let says = |stepped: &Stepped| {
            let apps = stepped.dropped.iter().map(|s| in_words(projects, &s.project, EnvTarget::Production));
            let said =
                apps.map(|app| format!("stopped serving {app} from {}: it stopped answering", failed.id));
            said.map(|what| (what, why.to_owned())).collect()
        };
        let drop = PoolStep::DropOn { server: &failed.id, cutoff: failover::cutoff(now) };
        Ok(self.take(&failed.team, drop, says).await?.unwrap_or_default().dropped)
    }

    /// The entry for an app started again elsewhere: why its server failed and, for a production, each custom domain
    /// that reaches it by an address and the record its owner now points at its new server.
    async fn started_again(
        &self,
        failed: &ServerRecord,
        again: Again<'_>,
        fleet: &[ServerRecord],
        projects: &[Project],
        why: &str,
    ) -> Result<Said, FailoverError> {
        let Again { app, to, serving } = again;
        let words = in_words(projects, &app.project, app.environment);
        let what = if serving {
            format!("kept {words} serving on {to}, its home now: {} stopped answering", failed.id)
        } else {
            format!("started {words} again on {to}: {} stopped answering", failed.id)
        };
        let mut detail = vec![why.to_owned()];
        if app.environment == EnvTarget::Production {
            let address = fleet.iter().find(|s| &s.id == to).and_then(|s| s.address);
            let domains = self.domains.list(&app.project).await?;
            let by_address = domains.iter().filter(|d| points_by_address(d, self.published));
            detail.extend(by_address.map(|domain| repoint(domain, to, address)));
        }
        Ok((what, detail.join("; ")))
    }

    /// Takes `step`, told to `team` by an entry for each of what `says` has for what it came to.
    async fn take(
        &self,
        team: &TeamId,
        step: PoolStep<'_>,
        says: impl Fn(&Stepped) -> Vec<Said> + Send + Sync,
    ) -> Result<Option<Stepped>, FailoverError> {
        let at = self.clock.now();
        let word = |(what, why)| {
            Word::said(Activity { team: team.clone(), at, by: WATCHER.to_owned(), what, why, done: true })
        };
        let words = |stepped: &Stepped| says(stepped).into_iter().map(word).collect();
        Ok(self.servers.step(self.activity, step, &words).await?)
    }
}

/// An entry's what and why.
type Said = (String, String);

/// The entry for a move the failover stopped, booked or staged, or ended after its switch: why, in `cancelled`.
fn stopped(projects: &[Project], moving: &Move, cancelled: &str) -> Said {
    let app = in_words(projects, &moving.project, moving.environment);
    (format!("stopped moving {app} from {} to {}", moving.from, moving.to), cancelled.to_owned())
}

/// An app the failover started elsewhere: where, and whether a spread of it served there already.
#[derive(Debug, Clone, Copy)]
struct Again<'a> {
    app: &'a Placement,
    to: &'a ServerId,
    serving: bool,
}

/// Whether `spread` is `app`'s production serving on `to`, which a failover there makes its home.
fn serves(spread: &Spread, app: &Placement, to: &ServerId) -> bool {
    app.environment == EnvTarget::Production
        && spread.project == app.project
        && &spread.server == to
        && spread.phase == SpreadPhase::Serving
}

/// The most routers one pass asks at once: each that is silent takes a socket for as long as the probe waits.
const MOST_ASKED: usize = 256;

/// What asking each of `servers`' routers came to, asked side by side: each team's first, then each one's second and so
/// on, so a team with a great many silent servers waits for its own.
pub(crate) async fn ask_routers<'s, U: UptimeProbe + ?Sized>(
    probe: &U,
    servers: Vec<&'s ServerRecord>,
) -> Vec<(&'s ServerRecord, Result<(), Unanswered>)> {
    let mut of_team: BTreeMap<&TeamId, usize> = BTreeMap::new();
    let mut turns: Vec<(usize, &ServerRecord)> = Vec::with_capacity(servers.len());
    for server in servers {
        let turn = of_team.entry(&server.team).or_default();
        turns.push((*turn, server));
        *turn += 1;
    }
    turns.sort_by_key(|(turn, _)| *turn);
    // Made before any is waited on: a closure over a borrowed server, held across the wait, is not `Send`.
    let asks: Vec<_> = turns
        .into_iter()
        .map(|(_, server)| async move { (server, ask_router(probe, server).await) })
        .collect();
    together(MOST_ASKED, asks).await
}

/// Asks `server`'s router, through `probe`, for its address on port 80: any answer at all is one. Why none came, when
/// none did, in the probe's words; a server whose agent did not say where it is reached is never asked.
async fn ask_router<U: UptimeProbe + ?Sized>(probe: &U, server: &ServerRecord) -> Result<(), Unanswered> {
    let Some(address) = server.address else { return Err(Unanswered::NoAddress) };
    let url = match address {
        IpAddr::V4(address) => format!("http://{address}/"),
        IpAddr::V6(address) => format!("http://[{address}]/"),
    };
    match probe.check(&url).await {
        Found::Answered { .. } => Ok(()),
        Found::Failed { why, .. } => Err(Unanswered::Failed(why)),
    }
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
