//! Logs on the wire: what agents send (already redacted), and what `weft logs` reads.

use serde::{Deserialize, Serialize};

use crate::bounded::{Batch, LONGEST_LINE, Name, Text};

/// The folder in a server's data directory where the router leaves each ended minute of the access log, a JSON
/// list of `AgentLogLine`s per file, for the agent to send and remove (decision 0059).
pub const ACCESS_LOG_DIR: &str = "access";

/// The process the access log's lines are logged as.
pub const ACCESS_PROCESS: &str = "access";

/// One line of a log as a server keeps it, whole however long it is (decision 0085).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// One line as an agent sends it: no longer than the control plane keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SentLine {
    #[schema(value_type = String)]
    pub project: Name,
    #[schema(value_type = String)]
    pub revision: Name,
    #[schema(value_type = String)]
    pub process: Name,
    pub at: u64,
    #[schema(value_type = String)]
    pub text: Text<LONGEST_LINE>,
}

impl From<&AgentLogLine> for SentLine {
    fn from(line: &AgentLogLine) -> Self {
        Self {
            project: line.project.as_str().into(),
            revision: line.revision.as_str().into(),
            process: line.process.as_str().into(),
            at: line.at,
            text: line.text.as_str().into(),
        }
    }
}

/// The body of `POST /v1/agent/logs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LogBatch {
    #[schema(value_type = String)]
    pub server: Name,
    #[schema(value_type = Vec<SentLine>)]
    pub lines: Batch<SentLine>,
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
