//! Logs on the wire: what agents send (already redacted), and what `weft logs` reads.

use serde::{Deserialize, Serialize};

/// The folder in a server's data directory where the router leaves each ended minute of the access log, a JSON
/// list of `AgentLogLine`s per file, for the agent to send and remove (decision 0059).
pub const ACCESS_LOG_DIR: &str = "access";

/// The process the access log's lines are logged as.
pub const ACCESS_PROCESS: &str = "access";

/// One line an agent sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AgentLogLine {
    pub project: String,
    #[serde(deserialize_with = "weft_domain::cut_to::<200, _, _>")]
    pub revision: String,
    /// The process that printed it: `web`, `worker`.
    #[serde(deserialize_with = "weft_domain::cut_to::<200, _, _>")]
    pub process: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub text: String,
}

/// The body of `POST /v1/agent/logs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LogBatch {
    pub server: String,
    pub lines: Vec<AgentLogLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LogLineView {
    /// The line's place in the project's stream: ask for what came `after` it.
    pub seq: u64,
    pub revision: String,
    pub process: String,
    pub at: u64,
    pub text: String,
}

/// What `logs.get` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LogView {
    pub lines: Vec<LogLineView>,
    /// Where to read from next, to follow the stream: the last line's `seq`, or the `after` asked for.
    pub next: u64,
}
