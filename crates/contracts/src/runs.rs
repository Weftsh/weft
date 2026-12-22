//! One-off commands on the wire (decision 0083): one to start, and a run with what it has printed so far.

use serde::{Deserialize, Serialize};

/// A command to run against a deployment: production's when `deployment` is left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StartRun {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployment: Option<String>,
}

/// A run, as `runs.create` answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RunView {
    pub id: String,
    pub project: String,
    /// The deployment it runs against.
    pub deployment: String,
    /// `production` or `preview`: whose variables it runs with.
    pub environment: String,
    pub command: String,
    /// The server it runs on: the one that runs its app.
    pub server: String,
    /// `queued`, `running`, `succeeded` or `failed`.
    pub state: String,
    /// The command's exit code, once it has run to its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Why it failed, in a line a person can act on: its exit code, its time limit, or a server that went quiet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
}

impl RunView {
    /// Whether it has ended, one way or the other: nothing more of it is to come once its lines are read.
    pub fn ended(&self) -> bool {
        matches!(self.state.as_str(), "succeeded" | "failed")
    }
}

/// One line a run printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RunLine {
    /// The line's place in the project's log stream: ask for what came `after` it.
    pub seq: u64,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub text: String,
}

/// What `runs.get` answers: the run, and the lines it printed after the one asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RunOutput {
    pub run: RunView,
    pub lines: Vec<RunLine>,
    /// Where to read from next, to follow it: past every line read, its own or the project's others'.
    pub next: u64,
}

/// The process a run's output is logged as, in the project's stream (`weft logs`).
pub fn run_process(run: &str) -> String {
    format!("run:{run}")
}
