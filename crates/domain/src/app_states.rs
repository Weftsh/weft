//! What each server says of the apps it serves (decision 0097): running, idle, frozen, waking, or stopped for filling
//! its server's disk (decision 0185), when each was last visited and how long it may go unvisited before it freezes;
//! and how many more apps a server's free memory holds.
//!
//! They are what people read, so a frozen preview never takes anyone by surprise. One thing acts on them: a spread
//! starts serving once its server says the production's current revision runs there (decision 0178).

use std::time::Duration;

use crate::ids::{ProjectId, ServerId};
use crate::lifecycle::AppState;
use crate::one_line::SaidReason;
use crate::over_memory::OverMemory;
use crate::placement::{LEAST_MEMORY_MB, PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB};
use crate::time::Timestamp;

/// Why an app its server stopped is not running (decision 0185).
pub const STOPPED_WHY: &str = "its server stopped it: it was writing while the server's disk was nearly full. Deploy it again to start it";

/// How long nobody may open an app that freezes before it counts as idle.
pub const IDLE_AFTER: Duration = Duration::from_secs(60);

/// Whether an app sleeps, as its server says: least awake first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Awake {
    /// Stopped by its server for writing while the disk was under its floor (decision 0185): nothing wakes it, and a
    /// deploy starts the new revision.
    Stopped,
    /// Stopped, or being stopped: the next visit wakes it.
    Frozen,
    /// Being started again: visits wait for it.
    Waking,
    /// Serving, idle or not.
    Running,
}

impl Awake {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Frozen => "frozen",
            Self::Waking => "waking",
            Self::Running => "running",
        }
    }

    /// Also reads `idle`, which is running.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "stopped" => Some(Self::Stopped),
            "frozen" => Some(Self::Frozen),
            "waking" => Some(Self::Waking),
            "running" | "idle" => Some(Self::Running),
            _ => None,
        }
    }
}

/// One deployment a server serves, as it last said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerApp {
    pub project: ProjectId,
    pub revision: String,
    pub awake: Awake,
    /// When someone last opened it, or when its router first saw it if nobody has since; `None` when its router has
    /// not seen it.
    pub last_visit: Option<Timestamp>,
    /// How long it may go unvisited before it freezes; `None` when it never freezes.
    pub freeze_after: Option<Duration>,
    /// The deployment production points at, while its server has no build of it and serves this one in its place.
    pub stands_in_for: Option<StandsInFor>,
    /// That it went over its memory there, for a server that has seen it do so in the last 24 hours.
    pub over_memory: Option<OverMemory>,
}

/// The deployment an app is served in place of (decision 0222).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandsInFor {
    pub revision: String,
    /// Why its last build on that server failed; `None` until one has.
    pub failed: Option<SaidReason>,
}

impl StandsInFor {
    /// What `why` says in a line: its first, and where that leads to a command's output, the output's last, which is
    /// where a command says what went wrong. The server's log has the rest.
    pub fn held(why: impl AsRef<str>) -> SaidReason {
        let mut lines = why.as_ref().lines().map(str::trim).filter(|line| !line.is_empty());
        let first = lines.next().unwrap_or("its build failed");
        match lines.next_back().filter(|_| first.ends_with(':')) {
            Some(last) => SaidReason::new(&format!("{first} {last}")),
            None => SaidReason::new(first.trim_end_matches(':')),
        }
    }
}

impl ServerApp {
    /// Its state at `now`: idle once it may freeze and nobody has opened it for `IDLE_AFTER`.
    pub fn state(&self, now: Timestamp) -> AppState {
        match self.awake {
            Awake::Stopped => AppState::Failed,
            Awake::Frozen => AppState::Frozen,
            Awake::Waking => AppState::Waking,
            Awake::Running if self.idle_for(now).is_some_and(|idle| idle >= IDLE_AFTER) => AppState::Idle,
            Awake::Running => AppState::Running,
        }
    }

    /// Why it is not running, for an app its server stopped.
    #[must_use]
    pub const fn why(&self) -> Option<&'static str> {
        match self.awake {
            Awake::Stopped => Some(STOPPED_WHY),
            Awake::Frozen | Awake::Waking | Awake::Running => None,
        }
    }

    /// How long nobody has opened it, for an app awake that may freeze.
    pub fn idle_for(&self, now: Timestamp) -> Option<Duration> {
        self.freeze_after?;
        (self.awake == Awake::Running).then_some(())?;
        Some(now.since(self.last_visit?))
    }

    /// How long until it freezes, for an idle app; zero once its time is up and its router has yet to freeze it.
    pub fn freezes_in(&self, now: Timestamp) -> Option<Duration> {
        if self.state(now) != AppState::Idle {
            return None;
        }
        Some(self.freeze_after?.saturating_sub(self.idle_for(now)?))
    }
}

/// Everything a server last said of the apps it serves, and when it said it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerApps {
    pub server: ServerId,
    pub at: Timestamp,
    pub apps: Vec<ServerApp>,
    /// Each host's TLS/ACME standing from its router (decision 0210).
    pub tls: crate::ServerTls,
}

impl ServerApps {
    /// How many of its apps are in each state at `now`.
    pub fn counts(&self, now: Timestamp) -> StateCounts {
        let mut counts = StateCounts::default();
        for app in &self.apps {
            match app.state(now) {
                AppState::Idle => counts.idle += 1,
                AppState::Frozen => counts.frozen += 1,
                AppState::Waking => counts.waking += 1,
                AppState::Failed => counts.stopped += 1,
                _ => counts.running += 1,
            }
        }
        counts
    }
}

/// How many of a server's apps are in each state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StateCounts {
    pub running: u32,
    pub idle: u32,
    pub frozen: u32,
    pub waking: u32,
    /// Stopped by its server for filling its disk (decision 0185).
    pub stopped: u32,
}

/// Of the servers' words on one deployment, the most awake (decision 0097): an app moving between two servers runs on
/// one while the other has let it go. Ties go to the first.
pub fn most_awake<'a>(
    words: impl IntoIterator<Item = (&'a ServerId, &'a ServerApp)>,
) -> Option<(&'a ServerId, &'a ServerApp)> {
    words.into_iter().fold(None, |best, word| match best {
        Some(kept) if (kept.1.awake, kept.1.last_visit) >= (word.1.awake, word.1.last_visit) => Some(kept),
        _ => Some(word),
    })
}

/// How much of a server's memory is free, and how many more apps at Weft's own figures it holds (decision 0024).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub free_mb: u64,
    pub productions: u64,
    /// A project's previews, all its branches together.
    pub previews: u64,
}

impl Room {
    /// The least an app is set to: with less free, not even that one fits.
    pub const LEAST_MB: u64 = LEAST_MEMORY_MB as u64;

    /// What `memory_mb` holds once `reserved_mb` of it is set aside.
    pub const fn left(memory_mb: u64, reserved_mb: u64) -> Self {
        let free_mb = memory_mb.saturating_sub(reserved_mb);
        Self { free_mb, productions: free_mb / PRODUCTION_MEMORY_MB, previews: free_mb / PREVIEW_MEMORY_MB }
    }
}

#[cfg(test)]
#[path = "app_states_tests.rs"]
mod tests;
