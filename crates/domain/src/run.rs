//! One-off commands (decision 0083): a shell command run once against a deployment, on the server that runs its app,
//! in a copy of its build with its variables. What a command may be, and how far a run has got, read from its job.

use crate::job::JobState;

/// The longest command a run takes, in bytes.
pub const LONGEST_COMMAND: usize = 4096;

/// How often a run is tried: once, since a command run twice (a migration) is worse than one not run.
/// `specs/tla/RunOnceMC.cfg` checks that one attempt never has two servers at work on it.
pub const RUN_ATTEMPTS: u32 = 1;

/// A shell command to run: any text a shell takes, on one line or several, up to `LONGEST_COMMAND` bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunCommand(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidCommand {
    #[error("a run needs a command to run")]
    Empty,
    #[error("a command is at most {LONGEST_COMMAND} bytes, and this one is {0}")]
    TooLong(usize),
    #[error("a command cannot hold a NUL character: a shell is never handed one")]
    Nul,
}

impl RunCommand {
    pub fn parse(text: &str) -> Result<Self, InvalidCommand> {
        if text.trim().is_empty() {
            return Err(InvalidCommand::Empty);
        }
        if text.len() > LONGEST_COMMAND {
            return Err(InvalidCommand::TooLong(text.len()));
        }
        if text.contains('\0') {
            return Err(InvalidCommand::Nul);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RunCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    /// The command ran to its end, with this exit code: 0 is success.
    Exited(i32),
    /// It did not end by itself, or never started: its time limit, a command or a build that was not there, or a
    /// server that went quiet. Why, in a line a person can act on.
    Stopped(String),
}

/// How a failed run's job says the command's exit code, which `RunState::of` reads back.
const EXITED: &str = "the command exited with code ";

impl RunEnd {
    /// The outcome its job is finished with: success for exit code 0, else a reason, which names the exit code.
    pub fn outcome(&self) -> Result<(), String> {
        match self {
            Self::Exited(0) => Ok(()),
            Self::Exited(code) => Err(format!("{EXITED}{code}")),
            Self::Stopped(why) => Err(why.clone()),
        }
    }

    /// The command's exit code, when it ran to its end.
    pub const fn exit_code(&self) -> Option<i32> {
        match self {
            Self::Exited(code) => Some(*code),
            Self::Stopped(_) => None,
        }
    }

    pub const fn succeeded(&self) -> bool {
        matches!(self, Self::Exited(0))
    }
}

/// How far a run has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    /// Waiting for its server to take it.
    Queued,
    /// Its server is running it.
    Running,
    Ended(RunEnd),
}

impl RunState {
    /// A run's state, read from its job's.
    pub fn of(job: &JobState) -> Self {
        match job {
            JobState::Queued => Self::Queued,
            JobState::Leased { .. } => Self::Running,
            JobState::Succeeded => Self::Ended(RunEnd::Exited(0)),
            JobState::Failed { reason } => Self::Ended(
                reason
                    .strip_prefix(EXITED)
                    .and_then(|code| code.parse().ok())
                    .map_or_else(|| RunEnd::Stopped(reason.clone()), RunEnd::Exited),
            ),
        }
    }

    /// The word the API says it with.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Ended(end) if end.succeeded() => "succeeded",
            Self::Ended(_) => "failed",
        }
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
