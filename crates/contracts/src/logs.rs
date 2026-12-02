//! Logs on the wire: what agents send (already redacted), and what `weft logs` reads.

use serde::{Deserialize, Serialize};

/// One line an agent sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLogLine {
    pub project: String,
    pub revision: String,
    /// The process that printed it: `web`, `worker`.
    pub process: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    pub text: String,
}

/// The body of `POST /v1/agent/logs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogBatch {
    pub server: String,
    pub lines: Vec<AgentLogLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLineView {
    /// The line's place in the project's stream: ask for what came `after` it.
    pub seq: u64,
    pub revision: String,
    pub process: String,
    pub at: u64,
    pub text: String,
}

/// What `logs.get` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogView {
    pub lines: Vec<LogLineView>,
    /// Where to read from next, to follow the stream: the last line's `seq`, or the `after` asked for.
    pub next: u64,
}
