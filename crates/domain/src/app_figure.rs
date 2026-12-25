//! What memory a deploy gets as it is handed to its app's server, and which deploy decides that for the app (decision
//! 0257): `Hand` in `specs/tla/AppMemory.tla`. More is set aside in the step that finds the room, less only once the
//! deploy is live, which is a later step's (`Settle`, `AppMemory::settled`).

use crate::{EnvTarget, MemoryFigures, Need, ProjectId, RevisionId, ServerId, Timestamp};

/// The deploy that has the say over how much memory its app has set aside (`by` in the model): the newest one handed
/// out, by when it was made, since revision ids have no order. Of two made in the same millisecond it is the one handed
/// out later, because the queue hands an app's deploys out oldest first.
///
/// While no deploy has the say, one handed what is set aside already does not take it, so an older deploy handed out
/// again after it does: that can raise what is set aside, or be refused with [`NotHanded::NoRoom`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub deploy: RevisionId,
    pub made_at: Timestamp,
    /// The figure it was handed, which may be less than what is set aside until it is live.
    pub memory_mb: u64,
}

/// The app a deploy has the say over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSay {
    pub project: ProjectId,
    pub environment: EnvTarget,
    pub say: Say,
}

/// A server asks for a deploy of an app, whose project says `figures` now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wants {
    pub project: ProjectId,
    pub environment: EnvTarget,
    pub server: ServerId,
    pub deploy: RevisionId,
    pub made_at: Timestamp,
    pub figures: MemoryFigures,
}

/// A placed app and the server that asks for a deploy of it, all read in one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMemory {
    pub placed_on: ServerId,
    /// What is set aside for it there.
    pub aside_mb: u64,
    /// Where a move of it holds room (`MovePhase::holds_room`).
    pub moving_to: Option<ServerId>,
    /// `None` until a deploy was handed out with another figure than what was set aside.
    pub say: Option<Say>,
    /// Whether the agent of the server that asks takes memory figures, by what it said last.
    pub takes_memory: bool,
    /// What that server has left beside all it has promised, this app's own included: `None` while its agent has not
    /// said its memory, which is room for anything.
    pub free_mb: Option<u64>,
}

impl AppMemory {
    /// The figure a deploy of it made at `made_at`, which needs `need`, is handed on the server that asks, or that there
    /// is no room for it. It only reads, so what says why a deploy waits asks it too.
    pub fn figure_for(&self, need: &Need, made_at: Timestamp) -> Result<u64, NotHanded> {
        // The move holds the figure the app has on its target: another one waits for the next deploy.
        if self.is_decided_after(made_at) || self.moving_to.is_some() {
            return Ok(self.aside_mb);
        }
        let memory_mb = need.memory_by_agent(self.takes_memory);
        // An agent from before the figures holds the app to its own whatever is set aside, so that is never refused.
        let free = self.free_mb.filter(|_| self.takes_memory);
        match free.map(|free| self.aside_mb.saturating_add(free)) {
            Some(room_mb) if memory_mb > room_mb => Err(NotHanded::NoRoom { room_mb }),
            _ => Ok(memory_mb),
        }
    }

    /// What is set aside for the app from now on, `live` being its deploy that is live: less than was, or `None` to
    /// change nothing. Only the deploy with the say decides it, and not while a move holds the old figure on its target.
    pub fn settled(&self, live: &RevisionId) -> Option<u64> {
        let say = self.say.as_ref().filter(|say| say.deploy == *live && self.moving_to.is_none())?;
        (say.memory_mb < self.aside_mb).then_some(say.memory_mb)
    }

    /// Whether a deploy made after `made_at` has the say.
    fn is_decided_after(&self, made_at: Timestamp) -> bool {
        self.say.as_ref().is_some_and(|say| say.made_at > made_at)
    }
}

/// What a deploy is handed out with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    pub memory_mb: u64,
    /// What is set aside for the app from now on and who has the say, to be written in the same step: `None` to write
    /// nothing.
    pub write: Option<(u64, Say)>,
}

/// Why a deploy is not handed out. Nothing is written then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotHanded {
    #[error("the app is neither on this server nor on its way there")]
    NotThere,
    #[error("the server has room for {room_mb} MB of this app")]
    NoRoom {
        /// What the app could have there, counting what it has.
        room_mb: u64,
    },
}

/// Whether a deploy is handed to the server that asks, and with what memory. `app` is `None` while it is placed
/// nowhere.
pub fn hand(wants: &Wants, app: Option<&AppMemory>) -> Result<Handed, NotHanded> {
    let there =
        |app: &&AppMemory| app.placed_on == wants.server || app.moving_to.as_ref() == Some(&wants.server);
    let app = app.filter(there).ok_or(NotHanded::NotThere)?;
    let aside = app.aside_mb;
    let memory_mb = app.figure_for(&Need::by_figures(wants.environment, &wants.figures), wants.made_at)?;
    if app.is_decided_after(wants.made_at) || (app.say.is_none() && memory_mb == aside) {
        return Ok(Handed { memory_mb, write: None });
    }
    let say = Say { deploy: wants.deploy.clone(), made_at: wants.made_at, memory_mb };
    Ok(Handed { memory_mb, write: Some((aside.max(memory_mb), say)) })
}

#[cfg(test)]
#[path = "app_figure_tests.rs"]
mod tests;
