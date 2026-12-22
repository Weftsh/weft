//! Staged agent updates (decision 0069): a signed release reaches the canary (1% of the servers it moves, at
//! least one), then early (10%, at least one), then all of them, moving on only when every server the stage
//! reaches has taken it and reported healthy. How a server is comes from that server alone, and the servers are many
//! teams': one unhealthy server holds the release back from its own team, whose servers go back to the version they
//! ran before, and only servers of several teams halt it for everyone, as does the kill switch. A server that takes
//! it once the rollout has finished is alone if it fails. `specs/tla/AgentUpdate.tla` models control planes sharing
//! the rollout, answers on their way, and servers updating, failing, vanishing and going back at once.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{ServerId, TeamId};
use crate::text::without_nul;

#[path = "rollout_away.rs"]
mod away;
pub use away::{LISTENING_GAP_SECONDS, Listening};
#[path = "rollout_unfetched.rs"]
mod unfetched;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Canary,
    Early,
    All,
}

impl Stage {
    /// The share of servers this stage reaches, in percent.
    pub const fn percent(self) -> u8 {
        match self {
            Self::Canary => 1,
            Self::Early => 10,
            Self::All => 100,
        }
    }

    /// How many of `servers` this stage reaches: its share, rounded up, and at least one.
    pub fn reach(self, servers: usize) -> usize {
        let share = (servers * usize::from(self.percent())).div_ceil(100);
        share.max(1).min(servers)
    }

    const fn next(self) -> Option<Self> {
        match self {
            Self::Canary => Some(Self::Early),
            Self::Early => Some(Self::All),
            Self::All => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Canary => "canary",
            Self::Early => "early",
            Self::All => "all",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Canary, Self::Early, Self::All].into_iter().find(|stage| stage.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Healthy,
    Unhealthy,
    /// It could not get the release, which it never ran: no word on the release, and it asks again by itself.
    Unfetched,
    /// It asked again, was told to take it once more, and has not said yet how that went.
    Retaking,
}

impl Health {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Unhealthy => "unhealthy",
            Self::Unfetched => "unfetched",
            Self::Retaking => "retaking",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let all = [Self::Healthy, Self::Unhealthy, Self::Unfetched, Self::Retaking];
        all.into_iter().find(|health| health.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RolloutError {
    #[error("the rollout is halted")]
    Halted,
    #[error("every stage is done")]
    Complete,
    #[error("{waiting} server(s) in this stage do not run the release yet")]
    Waiting { waiting: usize },
}

/// How long a server that took the release has to call in on it before it counts as unhealthy.
pub const TAKE_WITHIN_SECONDS: u64 = 600;

/// How long nobody takes the release before the rollout moves on without those who might: longer than a build may
/// keep an agent from asking for work. A stage then stops waiting for a server it reaches that calls in and never
/// asks, and whichever asks next takes its place; and once every stage is reached, the rollout has finished.
pub const QUIET_SECONDS: u64 = 3600;

/// The fewest teams whose servers must be unhealthy for a release to be judged bad for every team's.
const TEAMS_TO_HALT: usize = 2;
/// And the part of the teams that took it which they must be: one in this many.
const SHARE_TO_HALT: usize = 4;

/// Where a server falls in every rollout, 0 to 99: stable, so the same servers go first each time and a
/// server's place does not change between releases.
pub fn cohort(server: &ServerId) -> u8 {
    let hash =
        server.as_str().bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    u8::try_from(hash % 100).unwrap_or(0)
}

/// A server the rollout moves, and the team it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub server: ServerId,
    pub team: TeamId,
}

/// A server told to take the release: whose it is, the version it ran before, when it was told, and how it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub team: TeamId,
    pub previous: String,
    pub at: u64,
    pub health: Option<Health>,
    /// What an unhealthy server said, or why it counts as unhealthy; why it could not get the release the last time
    /// (`unfetched`); or, before it is any of these, why it was offered the release a second time (`excuse`).
    pub detail: Option<String>,
}

/// What a claim is answered with, beside its job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Instruction {
    /// Take the release: answered only once the rollout records that the server took it.
    Take,
    /// Go back to the version it ran before.
    GoBack,
}

/// One release's progress through the stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollout {
    pub version: String,
    pub stage: Stage,
    pub halted: bool,
    /// Why it halted: the kill switch, or what the first unhealthy server said.
    pub halted_because: Option<String>,
    pub started_at: u64,
    /// When it had finished: set as a server takes the release long after every other did. From then on no
    /// server's word halts it or sends another server back: only the kill switch does.
    pub finished_at: Option<u64>,
    taken: BTreeMap<ServerId, Taken>,
}

impl Rollout {
    pub fn new(version: impl Into<String>, started_at: u64) -> Self {
        Self {
            version: version.into(),
            stage: Stage::Canary,
            halted: false,
            halted_because: None,
            started_at,
            finished_at: None,
            taken: BTreeMap::new(),
        }
    }

    /// A rollout as a store kept it.
    pub fn from_parts(
        version: String,
        stage: Stage,
        halted: bool,
        halted_because: Option<String>,
        started_at: u64,
        finished_at: Option<u64>,
        taken: BTreeMap<ServerId, Taken>,
    ) -> Self {
        Self { version, stage, halted, halted_because, started_at, finished_at, taken }
    }

    pub fn taken(&self) -> &BTreeMap<ServerId, Taken> {
        &self.taken
    }

    /// The servers this rollout moves, in the order the stages reach them: every server that called in on
    /// another version, and every one that took it. `servers` is each known server, its team and the version it runs.
    /// The operator's own team's come first, so a control plane others sign up to tries a release on servers whose
    /// word its operator can trust before it does on anyone else's.
    pub fn moves<'a>(
        &self,
        servers: impl IntoIterator<Item = (&'a ServerId, &'a TeamId, &'a str)>,
    ) -> Vec<Moved> {
        let mut moved: BTreeMap<&ServerId, &TeamId> = servers
            .into_iter()
            .filter(|(id, _, runs)| *runs != self.version || self.taken.contains_key(*id))
            .map(|(id, team, _)| (id, team))
            .collect();
        moved.extend(self.taken.iter().map(|(id, taken)| (id, &taken.team)));
        let mut moved: Vec<Moved> =
            moved.into_iter().map(|(id, team)| Moved { server: id.clone(), team: team.clone() }).collect();
        let operators = TeamId::first();
        moved.sort_by_cached_key(|m| (m.team != operators, cohort(&m.server), m.server.clone()));
        moved
    }

    /// The teams the release is held back from: those with a server that took it before the rollout finished and
    /// was unhealthy. Their servers that took it go back, and the rest do not take it.
    pub fn held_back(&self) -> BTreeSet<&TeamId> {
        let counts = |t: &&Taken| {
            t.health == Some(Health::Unhealthy) && self.finished_at.is_none_or(|finished| t.at < finished)
        };
        self.taken.values().filter(counts).map(|t| &t.team).collect()
    }

    /// Whether `server` of `team` is one to take the release at `now`: the current stage reaches it, among the servers
    /// the rollout moves (`moves`), or it stands in for one that does not take it.
    fn reaches(&self, (server, team): (&ServerId, &TeamId), moved: &[Moved], now: u64) -> bool {
        self.stage == Stage::All
            || self.stands_in(team, now)
            || self.reached(moved, &self.held_back()).any(|s| s == server)
    }

    /// The servers the current stage reaches: the first of those moved, but for the teams it is held back from,
    /// whose place the next in order take.
    fn reached<'a>(
        &self,
        moved: &'a [Moved],
        held_back: &BTreeSet<&TeamId>,
    ) -> impl Iterator<Item = &'a ServerId> {
        let left: Vec<&ServerId> =
            moved.iter().filter(|m| !held_back.contains(&m.team)).map(|m| &m.server).collect();
        let reach = self.stage.reach(left.len());
        left.into_iter().take(reach)
    }

    /// Whether none of `taken` was told to take the release for `QUIET_SECONDS`.
    fn quiet<'a>(&self, taken: impl Iterator<Item = (&'a ServerId, &'a Taken)>, now: u64) -> bool {
        let last = taken.map(|(_, t)| t.at).fold(self.started_at, u64::max);
        now >= last.saturating_add(QUIET_SECONDS)
    }

    /// What to tell `server` of `team`, which runs `runs`: to take the release, to go back, or nothing.
    pub fn instruction(
        &self,
        (server, team): (&ServerId, &TeamId),
        runs: &str,
        moved: &[Moved],
        now: u64,
    ) -> Option<Instruction> {
        let taken = self.taken.get(server);
        if self.halted || self.held_back().contains(team) {
            return (taken.is_some() && runs == self.version).then_some(Instruction::GoBack);
        }
        if runs == self.version {
            return None;
        }
        match taken {
            // It took it and has not reported: the answer may have been lost, so it is given again.
            Some(t) if t.is_trying() => Some(Instruction::Take),
            Some(t) if t.is_judged() => None,
            // Never told, or it could not get it and asks again.
            _ => self.reaches((server, team), moved, now).then_some(Instruction::Take),
        }
    }

    /// Records that `server` of `team`, running `previous`, took the release at `at`. With every stage reached and
    /// nobody taking it for so long, the rollout had finished before this one: it takes the release alone, however
    /// far behind this control plane's clock is.
    pub fn took(&mut self, (server, team): (&ServerId, &TeamId), previous: &str, at: u64) {
        if self.stage == Stage::All && self.finished_at.is_none() && self.quiet(self.took_it(), at) {
            self.finished_at = Some(at);
            // One that is trying it again, which nobody waited for, is alone if it fails as well.
            self.taken.values_mut().filter(|t| t.is_trying()).for_each(|t| t.at = at);
        }
        let at = self.finished_at.map_or(at, |finished| finished.max(at));
        match self.taken.get_mut(server) {
            Some(taken) => taken.told_again(previous, at),
            None => {
                let (team, previous) = (team.clone(), previous.to_owned());
                self.taken.insert(server.clone(), Taken { team, previous, at, health: None, detail: None });
            }
        }
    }

    /// What `server`'s claim says: the version it runs, and the release it could not run (it went back from it, or
    /// would not take it), with why. Running the release is healthy; not running it is not.
    pub fn heard(&mut self, server: &ServerId, runs: &str, failed: Option<(&str, &str)>) {
        let Some(taken) = self.taken.get_mut(server) else { return };
        if taken.is_judged() {
            return;
        }
        if runs == self.version {
            taken.health = Some(Health::Healthy);
            taken.detail = None;
        } else if let Some((version, why)) = failed.filter(|(version, _)| *version == self.version) {
            taken.health = Some(Health::Unhealthy);
            taken.detail = Some(without_nul(format!("did not run {version}: {why}")));
        }
    }

    /// Takes in what `heard` and `overdue` recorded: halts the rollout if that is enough to, or else moves it on as
    /// many stages as it may, among the servers it moves (`moves`).
    pub fn settle(&mut self, moved: &[Moved], now: u64) {
        if self.finished_at.is_none() && self.judged_bad() {
            self.halt(self.first_unhealthy().unwrap_or_default());
        }
        while self.advance(moved, now).is_ok() {}
    }

    /// Whether what its servers said is enough to say the release is bad for every team's: servers of at least two
    /// teams were unhealthy, and of a fair share of the teams that took it. One team's servers alone, whatever they
    /// say and however many they are, never decide for another's.
    fn judged_bad(&self) -> bool {
        let held_back = self.held_back().len();
        let took = self.took_it().map(|(_, t)| &t.team).collect::<BTreeSet<_>>().len();
        held_back >= TEAMS_TO_HALT && held_back * SHARE_TO_HALT >= took
    }

    /// Why no server it moves (`moves`) takes the release any more: the rollout is halted, or it is held back from
    /// every team it moves, as from the one team of a control plane that has one.
    pub fn stopped(&self, moved: &[Moved]) -> Option<String> {
        if self.halted {
            return self.halted_because.clone();
        }
        let held_back = self.held_back();
        let mut teams = self.taken.values().map(|t| &t.team).chain(moved.iter().map(|m| &m.team));
        teams.all(|team| held_back.contains(team)).then(|| self.first_unhealthy()).flatten()
    }

    /// The first unhealthy server and what it said, or why it counts as unhealthy.
    fn first_unhealthy(&self) -> Option<String> {
        let unhealthy = self.taken.iter().filter(|(_, t)| t.health == Some(Health::Unhealthy));
        let (server, taken) = unhealthy.min_by_key(|(_, t)| t.at)?;
        Some(format!("{server} {}", taken.detail.as_deref().unwrap_or("is unhealthy")))
    }

    /// The kill switch: no server takes the release any more, and those that did go back.
    pub fn kill(&mut self) {
        self.halt("halted with `weft agents halt`".to_owned());
    }

    fn halt(&mut self, why: String) {
        if !self.halted {
            self.halted = true;
            self.halted_because = Some(why);
        }
    }

    /// Moves to the next stage once every server the current stage reaches, among those the rollout moves
    /// (`moves`), has taken the release and reported healthy, as has every other server that took it (`took_it`).
    /// Servers of the teams it is held back from are not waited for.
    pub fn advance(&mut self, moved: &[Moved], now: u64) -> Result<Stage, RolloutError> {
        if self.halted {
            return Err(RolloutError::Halted);
        }
        let next = self.stage.next().ok_or(RolloutError::Complete)?;
        let held_back = self.held_back();
        let took = self.took_it().filter(|(_, t)| !held_back.contains(&t.team));
        let (healthy, behind): (BTreeMap<_, _>, BTreeMap<_, _>) =
            took.partition(|(_, t)| t.health == Some(Health::Healthy));
        let reached: Vec<&ServerId> = self.reached(moved, &held_back).collect();
        let waiting = if self.quiet(self.took_it(), now) {
            // Others stand in for those it reaches that never take it: as many of them.
            behind.len().max(reached.len().saturating_sub(healthy.len()))
        } else {
            let not_yet = |s: &&&ServerId| !healthy.contains_key(**s) && !behind.contains_key(**s);
            behind.len() + reached.iter().filter(not_yet).count()
        };
        if waiting > 0 || healthy.is_empty() {
            return Err(RolloutError::Waiting { waiting });
        }
        self.stage = next;
        Ok(next)
    }
}

#[cfg(test)]
#[path = "rollout_tests.rs"]
mod tests;
