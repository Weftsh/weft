//! Where the control plane keeps uploads (decision 0096): each upload's record, and, for a team with no bucket of its
//! own, its archive until its build is over. `specs/tla/FolderUpload.tla` models what may happen to one at once.

use std::future::Future;

use weft_domain::{ProjectId, RevisionId, TeamId, Timestamp, Upload, UploadId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadStoreError {
    #[error("uploads are unavailable: {0}")]
    Unavailable(String),
}

/// Uploads, each one team's.
///
/// - `create` keeps a new upload's record, as given, and says whether it did: one the control plane is to keep is not
///   kept when it does not fit beside its team's others (`Upload::fits_beside`), counted as it is written, so uploads
///   made at once never pass the team's share together.
/// - `get` returns the upload `id` if it is `team`'s; none for another team's, as for one that never was.
/// - `hold` keeps `archive` as the whole archive of `team`'s upload `id` and marks it arrived, only if its record is
///   kept, is one the control plane keeps, has not arrived yet, and `archive` is exactly its `bytes` long; it says
///   whether it did. The caller has checked the archive's sha256.
/// - `archive` returns the archive held for `team`'s upload `id`, once it has arrived.
/// - `deploy` marks `team`'s upload `id` as deployed by `revision`, in one compare-and-set, only if its record is
///   kept, is `project`'s, was never deployed, has arrived if the control plane keeps it, and was made at or after
///   `made_since`; it returns the upload as it is then, or none when it did not.
/// - `for_revision` returns the upload `project`'s `revision` was deployed from, if any is kept.
/// - `remove` forgets `team`'s upload `id`, with any archive held for it. Removing one that is gone does nothing.
/// - `due` returns the uploads nobody deployed made before `undeployed`, and the deployed ones made before `deployed`:
///   at most `each` of one team and `most` in all, each team's oldest first, then each one's second oldest and so on,
///   so no team's many keep another's from being found.
/// - `list` returns `team`'s uploads, oldest first.
pub trait UploadStore: Send + Sync {
    fn create(&self, upload: &Upload) -> impl Future<Output = Result<bool, UploadStoreError>> + Send;

    fn get(
        &self,
        team: &TeamId,
        id: &UploadId,
    ) -> impl Future<Output = Result<Option<Upload>, UploadStoreError>> + Send;

    fn hold(
        &self,
        team: &TeamId,
        id: &UploadId,
        archive: Vec<u8>,
    ) -> impl Future<Output = Result<bool, UploadStoreError>> + Send;

    fn archive(
        &self,
        team: &TeamId,
        id: &UploadId,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, UploadStoreError>> + Send;

    fn deploy(
        &self,
        team: &TeamId,
        id: &UploadId,
        project: &ProjectId,
        revision: &RevisionId,
        made_since: Timestamp,
    ) -> impl Future<Output = Result<Option<Upload>, UploadStoreError>> + Send;

    fn for_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> impl Future<Output = Result<Option<Upload>, UploadStoreError>> + Send;

    fn remove(
        &self,
        team: &TeamId,
        id: &UploadId,
    ) -> impl Future<Output = Result<(), UploadStoreError>> + Send;

    fn due(
        &self,
        undeployed: Timestamp,
        deployed: Timestamp,
        each: usize,
        most: usize,
    ) -> impl Future<Output = Result<Vec<Upload>, UploadStoreError>> + Send;

    fn list(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Upload>, UploadStoreError>> + Send;
}
