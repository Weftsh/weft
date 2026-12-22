//! Agent updates (decision 0069): what each claim is answered with beside its job, and the operator's view of the
//! rollout and its kill switch. Each change reads the rollout, changes it and saves it by compare-and-set, and
//! reads it again when another control plane saved first (`specs/tla/AgentUpdate.tla`).

use weft_domain::{
    Instruction, Rollout, RolloutError, ServerId, ServerRecord, Stage, TAKE_WITHIN_SECONDS, Timestamp,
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
    /// The version its agent runs.
    pub runs: &'a str,
    /// Whether its agent can take a release itself.
    pub updates_itself: bool,
    /// The release it last went back from, and why.
    pub went_back: Option<(&'a str, &'a str)>,
}

/// The rollout as the operator sees it: the release the control plane names, its rollout once one has started,
/// the servers it moves in the order the stages reach them, and those on another version that cannot update
/// themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutOverview {
    pub release: String,
    pub rollout: Option<Rollout>,
    pub moved: Vec<ServerId>,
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
}

impl<R: RolloutStore + ?Sized, S: ServerStore + ?Sized, C: Clock + ?Sized> AgentUpdates<'_, R, S, C> {
    /// What to tell a server that claims work: to take the release, to go back, or nothing. What it said is
    /// recorded first (healthy on the release, unhealthy if it went back from it), then any server silent too
    /// long after taking it, then the stages move on as far as they may. "Take it" is answered only once the
    /// rollout records that the server took it.
    pub async fn heard(&self, calling: Calling<'_>) -> Result<Option<Instruction>, AgentUpdateError> {
        for _ in 0..MOST_TRIES {
            let now = self.seconds();
            let (mut rollout, revision) = self.current(now).await?;
            let before = rollout.clone();
            rollout.heard(calling.server, calling.runs, calling.went_back);
            rollout.overdue(now);
            let moved = self.moved(&rollout, &calling).await?;
            while rollout.advance(&moved).is_ok() {}
            let instruction = if calling.updates_itself {
                rollout.instruction(calling.server, calling.runs, &moved)
            } else {
                None
            };
            if instruction == Some(Instruction::Take) {
                rollout.took(calling.server, calling.runs, now);
            }
            if rollout == before {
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
            let (mut rollout, revision) = self.current(self.seconds()).await?;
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
        let fleet = self.servers.fleet(self.since()).await?;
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
        let release = self.release.to_owned();
        Ok(RolloutOverview { release, rollout: started, moved, cannot_update, routers_apart })
    }

    /// The rollout to the release and the revision it was read at: the stored one, or a new one in its place
    /// when the stored one moved to another release (saved over it, at its revision).
    async fn current(&self, now: u64) -> Result<(Rollout, Option<u64>), AgentUpdateError> {
        Ok(match self.rollouts.current().await? {
            Some((rollout, revision)) if rollout.version == self.release => (rollout, Some(revision)),
            Some((_, revision)) => (Rollout::new(self.release, now), Some(revision)),
            None => (Rollout::new(self.release, now), None),
        })
    }

    /// The servers the rollout moves, in the order the stages reach them, as far as `calling`'s claim needs
    /// them. Only a rollout still in its first stages reads every server: a halted one reaches nobody, and the
    /// last stage reaches every server it moves, `calling` among them, and has no stage after it to wait for.
    ///
    /// `calling` is among them though the fleet may not hold it: an agent that cannot read its routing table asks for a
    /// release alone, which is no heartbeat, and a control plane's only server would otherwise never be told of one.
    async fn moved(
        &self,
        rollout: &Rollout,
        calling: &Calling<'_>,
    ) -> Result<Vec<ServerId>, AgentUpdateError> {
        if rollout.halted {
            return Ok(Vec::new());
        }
        if rollout.stage == Stage::All {
            return Ok(vec![calling.server.clone()]);
        }
        let fleet = self.servers.fleet(self.since()).await?;
        // Its own word is the newest: the fleet's is from its last heartbeat, which an older agent there may have sent.
        let left_out = calling.updates_itself && movable(&fleet, rollout).all(|(id, _)| id != calling.server);
        let asking = left_out.then_some((calling.server, calling.runs));
        Ok(rollout.moves(movable(&fleet, rollout).chain(asking)))
    }

    fn seconds(&self) -> u64 {
        self.clock.now().as_millis() / 1000
    }

    /// Servers count while they call in: those quiet for longer than a server is given to take a release are
    /// left out, so a server that went away never holds a stage.
    fn since(&self) -> Timestamp {
        Timestamp::from_millis(self.clock.now().as_millis().saturating_sub(TAKE_WITHIN_SECONDS * 1000))
    }
}

/// Each server that can take the release itself, or already took it, with the version it runs.
fn movable<'a>(
    fleet: &'a [ServerRecord],
    rollout: &'a Rollout,
) -> impl Iterator<Item = (&'a ServerId, &'a str)> + 'a {
    fleet
        .iter()
        .filter(|r| r.updates_itself || rollout.taken().contains_key(&r.id))
        .map(|r| (&r.id, r.agent_version.as_str()))
}

/// Why a rollout does not move on, for the operator.
pub fn waiting_on(rollout: &Rollout, moved: &[ServerId]) -> Option<String> {
    let mut probe = rollout.clone();
    match probe.advance(moved) {
        Ok(_) | Err(RolloutError::Complete) => None,
        Err(error) => Some(error.to_string()),
    }
}

#[cfg(test)]
#[path = "agent_updates_tests.rs"]
mod tests;
