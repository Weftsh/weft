//! Where the control plane keeps what a project's processes printed: the newest lines of each project.

use std::future::Future;

use weft_domain::{ProjectId, Timestamp};

/// The most lines kept for one project; older ones make room.
pub const KEPT_LOG_LINES: usize = 5_000;

/// One line as an agent sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLogLine {
    pub revision: String,
    /// The process that printed it: `web`, `worker`.
    pub process: String,
    pub at: Timestamp,
    pub text: String,
}

/// One line as kept, with its place in the project's stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// Rises with every line kept for the project, so a reader can ask for what came after.
    pub seq: u64,
    pub revision: String,
    pub process: String,
    pub at: Timestamp,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogStoreError {
    #[error("logs are unavailable: {0}")]
    Unavailable(String),
}

/// A project's log stream.
///
/// - `append` keeps lines in the order given, each with a `seq` above every earlier line of the project,
///   and drops the oldest beyond `KEPT_LOG_LINES`.
/// - `tail` returns the newest `limit` lines, oldest first; `after` returns the lines after `seq`, oldest
///   first, at most `limit`.
pub trait LogStore: Send + Sync {
    fn append(
        &self,
        project: &ProjectId,
        lines: Vec<NewLogLine>,
    ) -> impl Future<Output = Result<(), LogStoreError>> + Send;

    fn tail(
        &self,
        project: &ProjectId,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<LogLine>, LogStoreError>> + Send;

    fn after(
        &self,
        project: &ProjectId,
        seq: u64,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<LogLine>, LogStoreError>> + Send;
}
