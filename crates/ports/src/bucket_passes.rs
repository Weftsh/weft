//! The passes over the teams' buckets, which let go of what they hold of deployments that are gone (decision 0258;
//! `SweepReads` and `SweepNotes` in `specs/tla/PreviewRemoval.tla`): kept with the deployments they are of.

use std::future::Future;

use weft_domain::{ProjectId, RevisionId, Timestamp};

use crate::DeploymentStoreError;

/// A deployment that is gone, of which its team's bucket may still hold something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncleared {
    pub project: ProjectId,
    pub revision: RevisionId,
    /// When the first pass over it was noted; none before that.
    pub first: Option<Timestamp>,
}

/// Two passes are made over a deployment that is gone, and then none ever again.
///
/// - `uncleared` gives those of `projects`' deployments that are gone (`Revision::gone`) and wait for a pass: the first, or
///   the last where the first was noted at `first_by` or before. At most `most`, the oldest deployments first.
/// - `note_pass` notes at `now` a pass over one as `uncleared` gave it: its first, or its last, which it is then done with.
///   Where another pass was noted since, it changes nothing: two control planes at once make one pass, not two.
pub trait BucketPasses: Send + Sync {
    fn uncleared(
        &self,
        projects: &[ProjectId],
        first_by: Timestamp,
        most: usize,
    ) -> impl Future<Output = Result<Vec<Uncleared>, DeploymentStoreError>> + Send;

    fn note_pass(
        &self,
        of: &Uncleared,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;
}
