//! Staged agent updates (decision 0069): a signed release reaches the canary (1% of the servers it moves, at
//! least one), then early (10%, at least one), then all of them, moving on only when every server the stage
//! reaches has taken it and reported healthy. One unhealthy server halts the rollout, as does the kill switch, and halted servers go
//! back to the version they ran before. `specs/tla/AgentUpdate.tla` models control planes sharing the rollout,
//! answers on their way, and servers updating, failing, vanishing and going back at once.

use std::collections::BTreeMap;

use crate::ids::ServerId;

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
}

impl Health {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Unhealthy => "unhealthy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Healthy, Self::Unhealthy].into_iter().find(|health| health.as_str() == s)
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

/// Where a server falls in every rollout, 0 to 99: stable, so the same servers go first each time and a
/// server's place does not change between releases.
pub fn cohort(server: &ServerId) -> u8 {
    let hash =
        server.as_str().bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    u8::try_from(hash % 100).unwrap_or(0)
}

/// A server that took the release: the version it ran before, when it took it, and how it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub previous: String,
    pub at: u64,
    pub health: Option<Health>,
    /// What an unhealthy server said, or why it counts as unhealthy.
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
        taken: BTreeMap<ServerId, Taken>,
    ) -> Self {
        Self { version, stage, halted, halted_because, started_at, taken }
    }

    pub fn taken(&self) -> &BTreeMap<ServerId, Taken> {
        &self.taken
    }

    /// The servers this rollout moves, in the order the stages reach them: every server that called in on
    /// another version, and every one that took it. `servers` is each known server and the version it runs.
    pub fn moves<'a>(&self, servers: impl IntoIterator<Item = (&'a ServerId, &'a str)>) -> Vec<ServerId> {
        let mut moved: Vec<ServerId> = servers
            .into_iter()
            .filter(|(id, runs)| *runs != self.version || self.taken.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in self.taken.keys() {
            if !moved.contains(id) {
                moved.push(id.clone());
            }
        }
        moved.sort_by(|a, b| cohort(a).cmp(&cohort(b)).then_with(|| a.cmp(b)));
        moved
    }

    /// Whether the current stage reaches `server`, among the servers the rollout moves (`moves`).
    pub fn reaches(&self, server: &ServerId, moved: &[ServerId]) -> bool {
        let reach = self.stage.reach(moved.len());
        !self.halted && moved.iter().take(reach).any(|s| s == server)
    }

    /// What to tell `server`, which runs `runs`: to take the release, to go back, or nothing.
    pub fn instruction(&self, server: &ServerId, runs: &str, moved: &[ServerId]) -> Option<Instruction> {
        let taken = self.taken.get(server);
        if self.halted {
            return (taken.is_some() && runs == self.version).then_some(Instruction::GoBack);
        }
        if runs == self.version {
            return None;
        }
        match taken {
            // It took it and has not reported: the answer may have been lost, so it is given again.
            Some(t) if t.health.is_none() => Some(Instruction::Take),
            Some(_) => None,
            None => self.reaches(server, moved).then_some(Instruction::Take),
        }
    }

    /// Records that `server`, running `previous`, took the release at `at`.
    pub fn took(&mut self, server: &ServerId, previous: &str, at: u64) {
        self.taken.entry(server.clone()).or_insert(Taken {
            previous: previous.to_owned(),
            at,
            health: None,
            detail: None,
        });
    }

    /// What `server`'s claim says: the version it runs, and the release it could not run (it went back from it, or
    /// would not take it), with why. Running the release is healthy; not running it is not, and halts the rollout.
    pub fn heard(&mut self, server: &ServerId, runs: &str, failed: Option<(&str, &str)>) {
        let Some(taken) = self.taken.get_mut(server) else { return };
        if taken.health.is_some() {
            return;
        }
        if runs == self.version {
            taken.health = Some(Health::Healthy);
        } else if let Some((version, why)) = failed.filter(|(version, _)| *version == self.version) {
            let detail = format!("did not run {version}: {why}");
            taken.health = Some(Health::Unhealthy);
            taken.detail = Some(detail.clone());
            self.halt(format!("{server} {detail}"));
        }
    }

    /// Counts as unhealthy every server that took the release and has not called in on it within
    /// `TAKE_WITHIN_SECONDS`, halting the rollout.
    pub fn overdue(&mut self, now: u64) {
        let late: Vec<ServerId> = self
            .taken
            .iter()
            .filter(|(_, t)| t.health.is_none() && now >= t.at + TAKE_WITHIN_SECONDS)
            .map(|(id, _)| id.clone())
            .collect();
        for server in late {
            let detail = format!("took {} and has not called in on it within ten minutes", self.version);
            self.halt(format!("{server} {detail}"));
            if let Some(taken) = self.taken.get_mut(&server) {
                taken.health = Some(Health::Unhealthy);
                taken.detail = Some(detail);
            }
        }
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
    /// (`moves`), has taken the release and reported healthy, as has every other server that took it.
    pub fn advance(&mut self, moved: &[ServerId]) -> Result<Stage, RolloutError> {
        if self.halted {
            return Err(RolloutError::Halted);
        }
        let next = self.stage.next().ok_or(RolloutError::Complete)?;
        let reached = moved.iter().take(self.stage.reach(moved.len()));
        let mut counted: Vec<&ServerId> = reached.chain(self.taken.keys()).collect();
        counted.sort();
        counted.dedup();
        let healthy = |s: &&ServerId| self.taken.get(*s).is_some_and(|t| t.health == Some(Health::Healthy));
        let waiting = counted.iter().filter(|s| !healthy(s)).count();
        if waiting > 0 || counted.is_empty() {
            return Err(RolloutError::Waiting { waiting });
        }
        self.stage = next;
        Ok(next)
    }
}

#[cfg(test)]
#[path = "rollout_tests.rs"]
mod tests;
