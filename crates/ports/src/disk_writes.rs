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

/// A project's measures.
///
/// - `record` keeps `server`'s measure of each revision in `measured`, sent at `at` (milliseconds since the epoch),
///   in place of what it last said of that revision; a revision measured with nothing written is forgotten for that
///   server. Revisions it does not name keep what it said of them before.
/// - `read` returns each revision's measures sent at or after `since`, merged across servers
///   (`DiskWrites::merged`), by revision; a revision none measured then is absent.
pub trait DiskWriteStore: Send + Sync {
    fn record(
        &self,
        project: &ProjectId,
        server: &str,
        measured: Vec<(String, DiskWrites)>,
        at: u64,
    ) -> impl Future<Output = Result<(), DiskWriteStoreError>> + Send;

    fn read(
        &self,
        project: &ProjectId,
        since: u64,
    ) -> impl Future<Output = Result<BTreeMap<String, DiskWrites>, DiskWriteStoreError>> + Send;
}
