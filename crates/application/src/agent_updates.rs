//! Agent updates (decision 0069): what each claim is answered with beside its job, and the operator's view of the
//! rollout and its kill switch. Each change reads the rollout, changes it and saves it by compare-and-set, and
//! reads it again when another control plane saved first (`specs/tla/AgentUpdate.tla`). A server that turns unhealthy
//! because the release broke its apps is told of to its team, in the step that saves it (`specs/tla/RolloutTold.tla`).

use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_domain::{
    Activity, Instruction, Listening, Moved, Rollout, RolloutError, ServerId, ServerRecord, Stage,
    TAKE_WITHIN_SECONDS, TeamId, Timestamp,
};
use weft_ports::{
    Clock, ProjectStore, RolloutStoreError, ServerStore, ServerStoreError, TellsOfRollout, Word,
};

use crate::offline::WATCHER;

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
    /// The release it last went back from, and why.
    pub went_back: Option<(&'a str, &'a str)>,
    /// It went back because no control plane answered it, as its agent says.
    pub unanswered: bool,
    /// The release it says broke apps of its, and the ids of their projects, each once. Nothing says that they are its
    /// team's: only the names of those that are leave here, and to that team alone.
    pub apps_silent: Option<(&'a str, &'a [&'a str])>,
}

/// The rollout as the operator sees it: the release named last, its rollout once a server has it or is to have it, why no
/// server takes it any more (halted, or held back from every team it moves), what it waits for otherwise,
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

/// What a claim is answered with beside its job, and the release it is about: the one named last, which is not always
/// this control plane's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAnswer {
    pub instruction: Instruction,
    pub release: String,
}

#[derive(Debug)]
pub struct AgentUpdates<'a, R: ?Sized, A: ?Sized, P: ?Sized, S: ?Sized, C: ?Sized> {
    pub rollouts: &'a R,
    /// The activity log, kept in the store of the rollouts.
    pub activity: &'a A,
    pub projects: &'a P,
    pub servers: &'a S,
    pub clock: &'a C,
    /// The release the control plane's servers run (`WEFT_RELEASE_VERSION`).
    pub release: &'a str,
    /// When the claims this control plane hears began, and whether its release was ever the one rolled out, kept for as
    /// long as it runs: how long it was away, and which release was named after which, are what no store can say.
    pub listening: &'a Mutex<Listening>,
}

impl<R, A, P, S, C> AgentUpdates<'_, R, A, P, S, C>
where
    R: TellsOfRollout<A> + ?Sized,
    A: Sync + ?Sized,
    P: ProjectStore + ?Sized,
    S: ServerStore + ?Sized,
    C: Clock + ?Sized,
{
    /// What to tell a server that claims work: to take the release, to go back, or nothing. What it said is
    /// recorded first (healthy on the release, unhealthy if it went back from it or it broke its apps), then any server silent too
    /// long after taking it, then the stages move on as far as they may. "Take it" is answered only once the
    /// rollout records that the server took it. What came of nobody being here to answer is held against no server.
    pub async fn heard(&self, calling: Calling<'_>) -> Result<Option<UpdateAnswer>, AgentUpdateError> {
        let (listening_since, listening) = {
            let mut listening = self.listening();
            (listening.heard(self.seconds()), *listening)
        };
        for _ in 0..MOST_TRIES {
            let now = self.seconds();
            let Current { mut rollout, revision, started } = self.current(now).await?;
            let before = rollout.clone();
            let excused = calling.went_back.is_some_and(|(version, _)| {
                calling.unanswered && rollout.excuse(calling.server, version, now, listening_since)
            });
            rollout.heard(calling.server, calling.runs, calling.went_back.filter(|_| !excused), now);
            // One found unhealthy already, by an earlier claim or another control plane, has been told of.
            let broke = calling.apps_silent.and_then(|(version, apps)| {
                rollout.silent(calling.server, calling.runs, (version, apps.len()), now).then_some(apps)
            });
            rollout.overdue(now, &listening);
            let moved = self.moved(&rollout, &calling).await?;
            rollout.settle(&moved, now);
            rollout.idle(&moved, now);
            let server = (calling.server, calling.team);
            let instruction = if calling.updates_itself {
                rollout.instruction(server, calling.runs, &moved, now)
            } else {
                None
            };
            if instruction == Some(Instruction::Take) {
                rollout.took(server, calling.runs, now);
            }
            let told =
                instruction.map(|instruction| UpdateAnswer { instruction, release: rollout.version.clone() });
            // A new one is kept though no server has to move: that ends the rollout it takes the place of, a halted one too.
            if rollout == before && started {
                return Ok(told);
            }
            let word = match broke {
                Some(apps) => Some(self.word(&rollout, &calling, apps).await),
                None => None,
            };
            if self.save(&rollout, revision, word.as_ref()).await? {
                return Ok(told);
            }
        }
        Err(AgentUpdateError::Contended)
    }

    /// What the team of the server that called is told of `apps` of its that the release broke. Names are its own
    /// projects' alone, looked for nowhere else; every other id is in the number. Names that cannot be read hold no
    /// server on a release that broke its apps: the word has the number then.
    async fn word(&self, rollout: &Rollout, calling: &Calling<'_>, apps: &[&str]) -> Word {
        let Calling { server, team, .. } = *calling;
        let own = self.projects.list(team).await.unwrap_or_else(|error| {
            tracing::warn!(%server, %error, "its team is told how many apps a release broke, and not which");
            Vec::new()
        });
        let name = |id: &&str| own.iter().find(|p| p.id.as_str() == *id).map(|p| p.name.as_str());
        let names: Vec<&str> = apps.iter().filter_map(name).collect();
        let (what, why) = rollout.broke_apps((server, team), &names, apps.len());
        let (team, by) = (team.clone(), WATCHER.to_owned());
        Word::mailed(Activity { team, at: self.clock.now(), by, what, why, done: true })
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
            if self.save(&rollout, revision, None).await? {
                return self.overview().await;
            }
        }
        Err(AgentUpdateError::Contended)
    }

    /// Where the rollout to the release named last stands.
    pub async fn overview(&self) -> Result<RolloutOverview, AgentUpdateError> {
        let Current { rollout, started, .. } = self.current(self.seconds()).await?;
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
            .filter(|r| !r.updates_itself && r.agent_version != rollout.version)
            .filter(|r| !rollout.taken().contains_key(&r.id))
            .collect();
        let (release, stopped) = (rollout.version.clone(), rollout.stopped(&moved));
        // One in the store with nobody to move and nobody who took it has nothing to say.
        let under_way = started && (rollout.halted || !moved.is_empty());
        let rollout = under_way.then_some(rollout);
        let waiting = rollout.as_ref().filter(|_| stopped.is_none());
        let waiting = waiting.and_then(|rollout| waiting_on(rollout, &moved, self.seconds()));
        Ok(RolloutOverview { release, rollout, stopped, waiting, moved, cannot_update, routers_apart })
    }

    /// The rollout to work on: the stored one, where it is to the release this control plane names or to one another
    /// named after it did; or else a new one, to take the stored one's place (saved over it, at its revision).
    /// Whether this one's release was ever there is looked up before the store is read, and again after: another claim
    /// may have put it there in between.
    async fn current(&self, now: u64) -> Result<Current, AgentUpdateError> {
        loop {
            let named = self.listening().named();
            let stored = self.rollouts.current().await?;
            let revision = stored.as_ref().map(|(_, revision)| *revision);
            let stored = stored.map(|(rollout, _)| rollout);
            if let Some(rollout) = stored.filter(|rollout| named || rollout.version == self.release) {
                self.listening().name();
                return Ok(Current { rollout, revision, started: true });
            }
            if named == self.listening().named() {
                return Ok(Current { rollout: Rollout::new(self.release, now), revision, started: false });
            }
        }
    }

    /// Saves over what was read at `revision`, with `word` of what it changes if there is one: whether it did, or
    /// another control plane saved first. What is saved is the rollout to this one's release, or its release was there
    /// before.
    async fn save(
        &self,
        rollout: &Rollout,
        revision: Option<u64>,
        word: Option<&Word>,
    ) -> Result<bool, AgentUpdateError> {
        let saved = match word {
            Some(word) => self.rollouts.save_telling(self.activity, rollout, revision, word).await?,
            None => self.rollouts.save(rollout, revision).await?,
        };
        let saved = saved.is_some();
        if saved {
            self.listening().name();
        }
        Ok(saved)
    }

    fn listening(&self) -> MutexGuard<'_, Listening> {
        self.listening.lock().unwrap_or_else(PoisonError::into_inner)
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
        let listening = self.listening().since(now);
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
