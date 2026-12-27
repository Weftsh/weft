//! Where the control plane keeps what each server last measured of its apps' files on its disk (decision 0082): one
//! measure per deployment and server, with when it was sent.

use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::{DiskWrites, ProjectId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiskWriteStoreError {
    #[error("what apps write to disk is unavailable: {0}")]
    Unavailable(String),
}

/// Each project's measures.
///
/// - `record_all` keeps `server`'s measure of each project's revision in `measured`, sent at `at` (milliseconds since
///   the epoch), in place of what it last said of that revision; a revision measured with nothing written is forgotten
///   for that server and that project. Revisions it does not name keep what it said of them before, and of one named
///   twice the last measure holds. All of it is kept or, where it fails, none.
/// - `record` is `record_all` of one project.
/// - `read` returns each revision's measures sent at or after `since`, merged across servers
///   (`DiskWrites::merged`), by revision; a revision none measured then is absent.
pub trait DiskWriteStore: Send + Sync {
    fn record_all(
        &self,
        server: &str,
        measured: Vec<(ProjectId, String, DiskWrites)>,
        at: u64,
    ) -> impl Future<Output = Result<(), DiskWriteStoreError>> + Send;

    fn record(
        &self,
        project: &ProjectId,
        server: &str,
        measured: Vec<(String, DiskWrites)>,
        at: u64,
    ) -> impl Future<Output = Result<(), DiskWriteStoreError>> + Send {
        let of_project = |(revision, writes)| (project.clone(), revision, writes);
        self.record_all(server, measured.into_iter().map(of_project).collect(), at)
    }

    fn read(
        &self,
        project: &ProjectId,
        since: u64,
    ) -> impl Future<Output = Result<BTreeMap<String, DiskWrites>, DiskWriteStoreError>> + Send;
}
