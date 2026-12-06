//! Running a build's commands on the server.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// One shell command to run.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec<'a> {
    pub command: &'a str,
    pub dir: &'a Path,
    /// The whole checkout the command builds, which it may change: `dir` is in it. A runner that holds a build
    /// apart (a container) shows it this, and nothing else of the server's data.
    pub checkout: &'a Path,
    pub env: &'a [(String, String)],
    pub timeout: Duration,
    /// A file to add everything the command prints to as it prints it, after a line naming the command
    /// (`$ <command>`): a build's log, which the agent sends on as it grows (decision 0053).
    pub output: Option<&'a Path>,
    /// A shell line to run in place of `command`, which runs it some other way (in a container of its own); the
    /// log and any error still name `command`, the repository's own words.
    pub wrapper: Option<&'a str>,
    /// The folder that is the command's home (`HOME`), kept between a project's builds (decision 0079): a runner
    /// that holds a build apart shows it this too, at the path it has on the server. None: a home of its own, gone
    /// when the command ends.
    pub home: Option<&'a Path>,
    /// An image's filesystem in `checkout`, for a command run against an app built from a Dockerfile (decision
    /// 0083): a runner that holds a build apart runs the command with it as its root, in place of the server's
    /// system, `dir` being the working directory in it, and `env` all the variables it has. One that does not runs
    /// it in `dir` as any other command.
    pub image_root: Option<&'a Path>,
    /// The folders of the runtime Weft provided for the build (decision 0090), each `bin` first on the command's
    /// `PATH`, in order: a runner that holds a build apart shows them read-only, at the paths they have on the server.
    pub toolchain: &'a [PathBuf],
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
