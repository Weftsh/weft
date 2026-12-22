//! Agent updates (decision 0069): what each claim is answered with beside its job, and the operator's view of the
//! rollout and its kill switch. Each change reads the rollout, changes it and saves it by compare-and-set, and
//! reads it again when another control plane saved first (`specs/tla/AgentUpdate.tla`).

use std::sync::{Mutex, PoisonError};

use weft_domain::{
    Instruction, Listening, Moved, Rollout, RolloutError, ServerId, ServerRecord, Stage, TAKE_WITHIN_SECONDS,
    TeamId, Timestamp,
};
use weft_ports::{Clock, RolloutStore, RolloutStoreError, ServerStore, ServerStoreError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentUpdateError {
    #[error(transparent)]
    Rollouts(#[from] RolloutStoreError),
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
    #[error("other control planes kept changing the rollout: try again")]
    Contended,
}

/// How many times a change is read and saved again while other control planes save first.
const MOST_TRIES: usize = 8;

/// What a server said in its claim.
#[derive(Debug, Clone, Copy)]
pub struct Calling<'a> {
    pub server: &'a ServerId,
    /// The team it is, as its key says: what it says of the release holds for no other team's servers.
    pub team: &'a TeamId,
    /// The version its agent runs.
    pub runs: &'a str,
    /// Whether its agent can take a release itself.
    pub updates_itself: bool,
    /// The release it last went back from, or could not take, and why.
    pub went_back: Option<(&'a str, &'a str)>,
    /// It went back because no control plane answered it, as its agent says.
    pub unanswered: bool,
    /// It never ran it: it could not get it, as its agent says, and asks for it again by itself.
    pub unfetched: bool,
}

/// The rollout as the operator sees it: the release the control plane names, its rollout once one has started,
/// why no server takes it any more (halted, or held back from every team it moves), what it waits for otherwise,
/// the servers it moves in the order the stages reach them, and those on another version that cannot update
/// themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutOverview {
    pub release: String,
    pub rollout: Option<Rollout>,
    pub stopped: Option<String>,
    pub waiting: Option<String>,
    pub moved: Vec<Moved>,
    pub cannot_update: Vec<ServerRecord>,
    /// Servers whose router serves by another release than their agent runs, with that release.
    pub routers_apart: Vec<(ServerRecord, String)>,
}

#[derive(Debug)]
pub struct AgentUpdates<'a, R: ?Sized, S: ?Sized, C: ?Sized> {
    pub rollouts: &'a R,
    pub servers: &'a S,
    pub clock: &'a C,
    /// The release the control plane's servers run (`WEFT_RELEASE_VERSION`).
    pub release: &'a str,
    /// When the claims this control plane hears began, kept for as long as it runs: how long it was away is what no
    /// store can say.
    pub listening: &'a Mutex<Listening>,
}

impl<R: RolloutStore + ?Sized, S: ServerStore + ?Sized, C: Clock + ?Sized> AgentUpdates<'_, R, S, C> {
    /// What to tell a server that claims work: to take the release, to go back, or nothing. What it said is
    /// recorded first (healthy on the release, unhealthy if it went back from it), then any server silent too
    /// long after taking it, then the stages move on as far as they may. "Take it" is answered only once the
    /// rollout records that the server took it. What came of nobody being here to answer is held against no server.
    pub async fn heard(&self, calling: Calling<'_>) -> Result<Option<Instruction>, AgentUpdateError> {
        let listening_since =
            self.listening.lock().unwrap_or_else(PoisonError::into_inner).heard(self.seconds());
        for _ in 0..MOST_TRIES {
            let now = self.seconds();
            let Current { mut rollout, revision, started } = self.current(now).await?;
            let before = rollout.clone();
            let excused = calling.went_back.is_some_and(|(version, _)| {
                calling.unanswered && rollout.excuse(calling.server, version, now, listening_since)
            });
            // It asks again by itself once it has waited: until then it is told of the release no more.
            let waits = calling.went_back.is_some_and(|(version, why)| {
                calling.unfetched && rollout.unfetched(calling.server, version, why)
            });
            let failed = calling.went_back.filter(|_| !excused && !calling.unfetched);
            rollout.heard(calling.server, calling.runs, failed);
            rollout.overdue(now, listening_since);
            let moved = self.moved(&rollout, &calling).await?;
            rollout.settle(&moved, now);
            let server = (calling.server, calling.team);
            let instruction = if calling.updates_itself {
                rollout.instruction(server, calling.runs, &moved, now)
            } else {
                None
            };
            let instruction = instruction.filter(|told| !waits || *told != Instruction::Take);
            if instruction == Some(Instruction::Take) {
                rollout.took(server, calling.runs, now);
            }
            // A new rollout is kept once it has a server to move, though none has taken it: how long it has waited
            // for the first is counted from then.
            if rollout == before && (started || moved.is_empty()) {
                return Ok(instruction);
            }
            if self.rollouts.save(&rollout, revision).await?.is_some() {
                return Ok(instruction);
            }
        }
        Err(AgentUpdateError::Contended)
    }

    /// The kill switch: no server takes the release from now on, and those that did are told to go back. A
    /// release no server has taken yet is halted before any does; a halted rollout is left as it is.
    pub async fn halt(&self) -> Result<RolloutOverview, AgentUpdateError> {
        for _ in 0..MOST_TRIES {
            let Current { mut rollout, revision, .. } = self.current(self.seconds()).await?;
            if rollout.halted {
                return self.overview().await;
            }
            rollout.kill();
            if self.rollouts.save(&rollout, revision).await?.is_some() {
                return self.overview().await;
            }
        }
        Err(AgentUpdateError::Contended)
    }

    /// Where the rollout to the control plane's release stands.
    pub async fn overview(&self) -> Result<RolloutOverview, AgentUpdateError> {
        let started = self.rollouts.current().await?.map(|(r, _)| r).filter(|r| r.version == self.release);
        let rollout = started.clone().unwrap_or_else(|| Rollout::new(self.release, self.seconds()));
        let fleet = self.servers.fleet(self.since(&rollout)).await?;
        let moved = rollout.moves(movable(&fleet, &rollout));
        // A server told to take a release moves its agent first and its router after: it is given the same time for both.
        let moving = |r: &ServerRecord| {
            rollout.taken().get(&r.id).is_some_and(|t| t.at + TAKE_WITHIN_SECONDS > self.seconds())
        };
        let routers_apart = fleet
            .iter()
            .filter(|r| !moving(r))
            .filter_map(|r| Some((r.clone(), r.router_apart()?.to_owned())))
            .collect();
        let cannot_update = fleet
            .into_iter()
            .filter(|r| !r.updates_itself && r.agent_version != self.release)
            .filter(|r| !rollout.taken().contains_key(&r.id))
            .collect();
        let stopped = rollout.stopped(&moved);
        let waiting = started.as_ref().filter(|_| stopped.is_none());
        let waiting = waiting.and_then(|rollout| waiting_on(rollout, &moved, self.seconds()));
        let release = self.release.to_owned();
        Ok(RolloutOverview {
            release,
            rollout: started,
            stopped,
            waiting,
            moved,
            cannot_update,
            routers_apart,
        })
    }

    /// The rollout to the release: the stored one, or a new one in its place when the stored one moved to another
    /// release (saved over it, at its revision).
    async fn current(&self, now: u64) -> Result<Current, AgentUpdateError> {
        let stored = self.rollouts.current().await?;
        let revision = stored.as_ref().map(|(_, revision)| *revision);
        let stored = stored.map(|(rollout, _)| rollout).filter(|rollout| rollout.version == self.release);
        let started = stored.is_some();
        Ok(Current { rollout: stored.unwrap_or_else(|| Rollout::new(self.release, now)), revision, started })
    }

    /// The servers the rollout moves, in the order the stages reach them. Only a rollout still in its first stages
    /// reads every server: a halted one reaches nobody, and the last stage reaches every server that asks, and has no
    /// stage after it to wait for.
    ///
    /// `calling` is among them though the fleet may not hold it: an agent that cannot read its routing table asks for a
    /// release alone, which is no heartbeat, and a control plane's only server would otherwise never be told of one.
    async fn moved(&self, rollout: &Rollout, calling: &Calling<'_>) -> Result<Vec<Moved>, AgentUpdateError> {
        if rollout.halted || rollout.stage == Stage::All {
            return Ok(Vec::new());
        }
        let fleet = self.servers.fleet(self.since(rollout)).await?;
        // Its own word is the newest: the fleet's is from its last heartbeat, which an older agent there may have sent.
        let left_out =
            calling.updates_itself && movable(&fleet, rollout).all(|(id, ..)| id != calling.server);
        let asking = left_out.then_some((calling.server, calling.team, calling.runs));
        Ok(rollout.moves(movable(&fleet, rollout).chain(asking)))
    }

    fn seconds(&self) -> u64 {
        self.clock.now().as_millis() / 1000
    }

    /// Servers count while they call in: those quiet for longer than a server is given to take a release are
    /// left out, so a server that went away never holds a stage. Until this control plane has been here to be called
    /// for as long, one that called at any time since the rollout started counts: a stage would otherwise be passed
    /// by the few that called first.
    fn since(&self, rollout: &Rollout) -> Timestamp {
        let now = self.seconds();
        let listening = self.listening.lock().unwrap_or_else(PoisonError::into_inner).since(now);
        let quiet = now.saturating_sub(TAKE_WITHIN_SECONDS);
        let since = if listening > quiet {
            quiet.min(rollout.started_at.saturating_sub(TAKE_WITHIN_SECONDS))
        } else {
            quiet
        };
        Timestamp::from_millis(since * 1000)
    }
}

/// The rollout to the release, the revision it was read at, and whether a store has kept it yet.
struct Current {
    rollout: Rollout,
    revision: Option<u64>,
    started: bool,
}

/// Each server that can take the release itself, or already took it, with its team and the version it runs.
fn movable<'a>(
    fleet: &'a [ServerRecord],
    rollout: &'a Rollout,
) -> impl Iterator<Item = (&'a ServerId, &'a TeamId, &'a str)> + 'a {
    fleet
        .iter()
        .filter(|r| r.updates_itself || rollout.taken().contains_key(&r.id))
        .map(|r| (&r.id, &r.team, r.agent_version.as_str()))
}

/// Why a rollout does not move on, for the operator.
fn waiting_on(rollout: &Rollout, moved: &[Moved], now: u64) -> Option<String> {
    let mut probe = rollout.clone();
    match probe.advance(moved, now) {
        Ok(_) | Err(RolloutError::Complete) => None,
        Err(error) => Some(error.to_string()),
    }
}

#[cfg(test)]
#[path = "agent_updates_tests.rs"]
mod tests;
