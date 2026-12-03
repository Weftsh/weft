//! Running a build's commands on the server.

use std::path::Path;
use std::time::Duration;

/// One shell command to run.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec<'a> {
    pub command: &'a str,
    pub dir: &'a Path,
    pub env: &'a [(String, String)],
    pub timeout: Duration,
    /// A file to add everything the command prints to as it prints it, after a line naming the command
    /// (`$ <command>`): a build's log, which the agent sends on as it grows (decision 0053).
    pub output: Option<&'a Path>,
}

/// How a command ended. `output_tail` is the end of its combined output, for a failure a person can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    pub succeeded: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_tail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("could not start `{command}`: {reason}")]
pub struct CommandError {
    pub command: String,
    pub reason: String,
}

pub trait CommandRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError>;
}
