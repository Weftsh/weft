//! What memory a deploy gets as it is handed to its app's server, and which deploy decides that for the app (decision
//! 0257): `Hand` in `specs/tla/AppMemory.tla`. More is set aside in the step that finds the room, less only once the
//! deploy is live, which is a later step's (`Settle`, `AppMemory::settled`). Both steps change every server a production
//! is spread over (decision 1028, `specs/tla/SpreadMemory.tla`).

use crate::{EnvTarget, MemoryFigures, Need, ProjectId, RevisionId, ServerId, Timestamp};

/// The deploy that has the say over how much memory its app has set aside (`by` in the model): the newest one handed
/// out, by when it was made, since revision ids have no order. Of two made in the same millisecond it is the one handed
/// out later, because the queue hands an app's deploys out oldest first.
///
/// While no deploy has the say, one handed the default, which is set aside already, does not take it, so an older deploy
/// handed out again after it does: that can raise what is set aside, or be refused with [`NotHanded::NoRoom`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub deploy: RevisionId,
    pub made_at: Timestamp,
    /// The figure it was handed, which may be less than what is set aside until it is live.
    pub memory_mb: u64,
    /// Whether that figure is its own (`own` in `SpreadMemory.tla`): `false` once another came with a server since. Only
    /// its own is ever set aside for a spread, or told to one.
    pub own: bool,
}

impl Say {
    /// What it is once its app, which had `had_mb` set aside, has `has_mb` on another server, by whether the agent there
    /// takes figures (`Lands`). A figure the app did not have, or that an older agent holds the deploy to, is from then
    /// on the deploy's, and not its own.
    #[must_use]
    pub fn landed(self, had_mb: u64, has_mb: u64, takes_memory: bool) -> Self {
        let another = has_mb != had_mb || (!takes_memory && self.memory_mb != has_mb);
        if another { Self { memory_mb: has_mb, own: false, ..self } } else { self }
    }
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
    /// What that move holds there, if it is one for memory (`MoveCause::Memory`): more than the app has.
    pub booked_mb: Option<u64>,
    /// `None` until a deploy was handed out with another figure than the default, or than what was set aside.
    pub say: Option<Say>,
    /// Whether the agent of the server that asks takes memory figures, by what it said last.
    pub takes_memory: bool,
    /// What that server has left beside all it has promised, this app's own included: `None` while its agent has not
    /// said its memory, which is room for anything.
    pub free_mb: Option<u64>,
}

/// A spread of a production that starts or serves, and its server, read in the same step. One that leaves keeps what it
/// has, so nobody asks about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpreadMemory {
    pub server: ServerId,
    pub serves: bool,
    /// What is set aside for it there.
    pub aside_mb: u64,
    pub takes_memory: bool,
    /// As `AppMemory::free_mb`, of its own server.
    pub free_mb: Option<u64>,
}

/// What a deploy changes of one spread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpreadStep {
    Gets {
        server: ServerId,
        memory_mb: u64,
    },
    /// It would run with less than its home, so it ends: at once while it starts, by leaving if it `served`.
    Ends {
        server: ServerId,
        served: bool,
        needs_mb: u64,
        /// What the app could have there, counting what it has: `None` where the agent is from before the figures.
        room_mb: Option<u64>,
    },
}

impl SpreadMemory {
    /// What becomes of it as its home has `home_mb` (`Raised`): nothing while it has no less.
    fn beside(&self, home_mb: u64) -> Option<SpreadStep> {
        if self.aside_mb >= home_mb {
            return None;
        }
        let server = self.server.clone();
        let ends = |room_mb| SpreadStep::Ends {
            server: self.server.clone(),
            served: self.serves,
            needs_mb: home_mb,
            room_mb,
        };
        let room = self.free_mb.map(|free| self.aside_mb.saturating_add(free));
        let need = Need::running_with(EnvTarget::Production, home_mb).never_less(self.takes_memory);
        Some(match (need, room) {
            (None, _) => ends(None),
            (Some(memory_mb), Some(room_mb)) if memory_mb > room_mb => ends(Some(room_mb)),
            (Some(memory_mb), _) => SpreadStep::Gets { server, memory_mb },
        })
    }

    /// What becomes of it once the deploy that has `live_mb` of its own is live: less, where it has more than its agent
    /// holds that deploy to.
    fn once_live(&self, live_mb: u64) -> Option<SpreadStep> {
        let memory_mb = Need::running_with(EnvTarget::Production, live_mb).memory_by_agent(self.takes_memory);
        (memory_mb < self.aside_mb).then(|| SpreadStep::Gets { server: self.server.clone(), memory_mb })
    }
}

impl AppMemory {
    /// The figure a deploy of it made at `made_at`, which needs `need`, is handed on the server that asks, or that there
    /// is no room for it. It only reads, so what says why a deploy waits asks it too. A move for memory changes nothing
    /// here, for the app's server is as short as it was: what one is handed then is `hand`'s to say.
    pub fn figure_for(&self, need: &Need, made_at: Timestamp) -> Result<u64, NotHanded> {
        // Any other move holds the figure the app has on its target: another one waits for the next deploy.
        if self.is_decided_after(made_at) || (self.moving_to.is_some() && self.booked_mb.is_none()) {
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

    /// What is set aside from now on for the app where it is placed, and what changes of its `spreads`, `live` being its
    /// deploy that is live: less than was on one of its servers, or `None` to change nothing. Only the deploy with the say decides it, with a figure of its
    /// own, and not while a move holds the old figure on its target.
    pub fn settled(&self, live: &RevisionId, spreads: &[SpreadMemory]) -> Option<(u64, Vec<SpreadStep>)> {
        let decides = |say: &&Say| say.deploy == *live && say.own && self.moving_to.is_none();
        let say = self.say.as_ref().filter(decides)?;
        // More where the target of a move for memory was handed it, and that move was cancelled: nobody found room for it
        // here (`Holds` in the model).
        let aside_mb = say.memory_mb.min(self.aside_mb);
        let spreads: Vec<_> = spreads.iter().filter_map(|spread| spread.once_live(say.memory_mb)).collect();
        (aside_mb < self.aside_mb || !spreads.is_empty()).then_some((aside_mb, spreads))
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
    /// What changes on the servers the app is spread to, in that step too.
    pub spreads: Vec<SpreadStep>,
}

/// Why a deploy is not handed out. Nothing is written then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotHanded {
    #[error("the app is neither on this server nor on its way there")]
    NotThere,
    #[error("the app leaves this server for more memory, and its deploys wait until it has")]
    Leaves,
    #[error("the server has room for {room_mb} MB of this app")]
    NoRoom {
        /// What the app could have there, counting what it has.
        room_mb: u64,
    },
    /// The store's to say, never `hand`'s: a later release wrote it, say. It is not that the store did not answer, and
    /// costs the app's own deploys alone.
    #[error("what is kept of the app's memory, or of its move, does not read back")]
    Unread,
}

/// Whether a deploy is handed to the server that asks, and with what memory. `app` is `None` while it is placed
/// nowhere, and `spreads` are its own that start or serve. None of those has less than the app's home after it, or it ends
/// (`Hand` in `specs/tla/SpreadMemory.tla`).
///
/// While a move for memory holds room, the server the app leaves is handed none of its deploys, and the target any with
/// what is booked there. Whether the target may ask is the claim's to say: only while nothing of the app is routed.
pub fn hand(wants: &Wants, app: Option<&AppMemory>, spreads: &[SpreadMemory]) -> Result<Handed, NotHanded> {
    let there =
        |app: &&AppMemory| app.placed_on == wants.server || app.moving_to.as_ref() == Some(&wants.server);
    let app = app.filter(there).ok_or(NotHanded::NotThere)?;
    let need = Need::by_figures(wants.environment, &wants.figures);
    let memory_mb = match app.booked_mb {
        Some(_) if app.placed_on == wants.server => return Err(NotHanded::Leaves),
        Some(booked_mb) => booked_mb,
        None => app.figure_for(&need, wants.made_at)?,
    };
    // A spread that starts later on an older agent has the default, and gets another figure once that agent is updated:
    // so a deploy with any other has the say, also where it is set aside already.
    let default = |aside_mb: u64| aside_mb == memory_mb && aside_mb == need.memory_by_agent(false);
    let nothing_set =
        app.say.is_none() && default(app.aside_mb) && spreads.iter().all(|s| default(s.aside_mb));
    if nothing_set || app.is_decided_after(wants.made_at) {
        return Ok(Handed { memory_mb, write: None, spreads: Vec::new() });
    }
    let moving = app.moving_to.is_some();
    // What a move holds may have come with a server, so it is the deploy's own only if it was the one before's.
    let own = !moving || app.say.as_ref().is_none_or(|say| say.own);
    let say = Say { deploy: wants.deploy.clone(), made_at: wants.made_at, memory_mb, own };
    // The server it leaves for memory has no room for what is booked on the target.
    let aside_mb = if app.booked_mb.is_some() { app.aside_mb } else { app.aside_mb.max(memory_mb) };
    let kept = if moving { &[] } else { spreads };
    let spreads = kept.iter().filter_map(|spread| spread.beside(aside_mb)).collect();
    Ok(Handed { memory_mb, write: Some((aside_mb, say)), spreads })
}

#[cfg(test)]
#[path = "app_figure_tests.rs"]
mod tests;
