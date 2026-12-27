//! Where the control plane keeps what a project's processes printed: the newest lines of each project, and each
//! build's output with its deployment (decisions 0008 and 0053).

use std::future::Future;

use weft_domain::{ProjectId, Timestamp};

/// The most lines kept for one project; older ones make room.
pub const KEPT_LOG_LINES: usize = 5_000;

/// The process a build's output is sent as.
pub const BUILD_PROCESS: &str = "build";

/// The most lines kept of one build's output; older ones make room.
pub const KEPT_BUILD_LINES: usize = 2_000;

/// The builds whose output is kept for one project: those written to most recently.
pub const KEPT_BUILDS: usize = 50;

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
/// - `append_projects` keeps each line for the project beside it, in the order given, each with a `seq` above every
///   earlier line of its project, and drops the oldest of those projects, and of no other, beyond `KEPT_LOG_LINES` each.
///   Lines from `BUILD_PROCESS` are kept a second time, as their revision's build log: its newest `KEPT_BUILD_LINES`, for
///   the `KEPT_BUILDS` revisions of each project written to last. All of it or nothing. Batches of the same projects at
///   the same moment, in whatever order each names them, never stop each other (`specs/tla/LogBatches.tla`): an old line
///   that one is dropping already is left to it, and what is then left over goes with the project's next lines.
/// - `append` does the same for one project.
/// - `tail` returns the newest `limit` lines, oldest first; `after` returns the lines after `seq`, oldest
///   first, at most `limit`.
/// - `build_log` returns a revision's build log after `seq`, oldest first, at most `limit`, numbered as
///   `append` numbers the stream (rising, so a reader can ask for what came after).
pub trait LogStore: Send + Sync {
    fn append_projects(
        &self,
        lines: Vec<(ProjectId, NewLogLine)>,
    ) -> impl Future<Output = Result<(), LogStoreError>> + Send;

    fn append(
        &self,
        project: &ProjectId,
        lines: Vec<NewLogLine>,
    ) -> impl Future<Output = Result<(), LogStoreError>> + Send {
        self.append_projects(lines.into_iter().map(|line| (project.clone(), line)).collect())
    }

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

    fn build_log(
        &self,
        project: &ProjectId,
        revision: &str,
        after: u64,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<LogLine>, LogStoreError>> + Send;
}
