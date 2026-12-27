//! Folders uploaded to deploy (decision 0096). An upload is made for a project and sent whole, by a URL signed for one
//! `PUT` to the team's bucket, or to the control plane when the team has none; a deploy marks it by one
//! compare-and-set on its record before the build is queued, so one upload is one deploy; the server that builds it
//! fetches it as its checkout; once the build has ended, or the sweep finds it stale, it goes, the archive first and
//! then the record. `specs/tla/FolderUpload.tla` holds what may happen to one at once.

use weft_domain::upload::{DEPLOYED_FOR, FETCH_WITHIN, SEND_WITHIN, UNDEPLOYED_FOR};
use weft_domain::{
    Job, Project, ProjectId, Revision, RevisionId, TeamId, Upload, UploadId, UploadPlace, UploadRefused,
};
use weft_ports::{
    BlobStore, Clock, DeploymentStore, Ids, JobQueue, MoveStore, ObjectStore, ServerStore, SignedFor,
    SignedUrl, SpreadStore, StoreError, UploadStore, UploadStoreError,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::{DeployError, check};
use crate::free_gate::PlanGate;

/// The most uploads one pass of the sweep looks at.
pub const MOST_SWEPT: usize = 500;
/// Of those, the most of one team's.
pub const MOST_SWEPT_OF_A_TEAM: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadsError {
    #[error(transparent)]
    Refused(#[from] UploadRefused),
    #[error("{0}")]
    Store(#[from] UploadStoreError),
    #[error("the team's bucket: {0}")]
    Bucket(#[from] StoreError),
    #[error("{0}")]
    Build(#[from] BuildError),
}

impl From<DeployError> for UploadsError {
    fn from(error: DeployError) -> Self {
        Self::Build(BuildError::Deploy(error))
    }
}

/// Where the CLI sends an upload's archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendTo {
    /// A URL signed for one `PUT` of it to the team's bucket.
    Bucket(SignedUrl),
    /// The control plane, with the caller's own token, until `until`.
    ControlPlane { until: weft_domain::Timestamp },
}

/// Where the server building a deploy of a folder fetches its archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchFrom {
    /// A URL signed for one `GET` of it from the team's bucket.
    Bucket(SignedUrl),
    /// The control plane, with the agent's own token.
    ControlPlane,
}

#[derive(Debug)]
pub struct Uploads<'a, U: ?Sized, I: ?Sized, C: ?Sized> {
    pub store: &'a U,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<U: UploadStore + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Uploads<'_, U, I, C> {
    /// A new upload of `bytes` whose SHA-256 is `sha256` for `project`, kept where the team keeps its data: its
    /// `bucket` when it has one, or else the control plane, which keeps only so much of one team's at once. Its record
    /// is kept before anything may be sent to it, so whatever arrives has a record to be found and removed by.
    pub async fn create<B: BlobStore>(
        &self,
        project: &Project,
        bytes: u64,
        sha256: &str,
        bucket: Option<&B>,
    ) -> Result<(Upload, SendTo), UploadsError> {
        Upload::check(bytes, sha256)?;
        let id = UploadId::parse(&self.ids.next("upl"))
            .map_err(|e| UploadStoreError::Unavailable(e.to_string()))?;
        let now = self.clock.now();
        let upload = Upload {
            id,
            team: project.team.clone(),
            project: project.id.clone(),
            bytes,
            sha256: sha256.to_owned(),
            place: if bucket.is_some() { UploadPlace::Bucket } else { UploadPlace::ControlPlane },
            arrived: false,
            deployed: None,
            created_at: now,
        };
        if !self.store.create(&upload).await? {
            return Err(UploadRefused::TooManyHeld.into());
        }
        let to = match bucket {
            Some(bucket) => SendTo::Bucket(bucket.sign(SignedFor::Put, &upload.key(), SEND_WITHIN, now)),
            None => SendTo::ControlPlane { until: now.plus(SEND_WITHIN) },
        };
        Ok((upload, to))
    }

    /// `team`'s upload `id` for `project`, when the control plane may still be sent its archive: one it keeps, made
    /// within its 15 minutes and not sent yet. Asked before a byte of an archive is read, which is as much as anyone
    /// with a token can make the control plane do for an upload that is not theirs, or is not there.
    pub async fn awaited(
        &self,
        team: &TeamId,
        project: &ProjectId,
        id: &UploadId,
    ) -> Result<Upload, UploadsError> {
        let upload = self.unsent(team, id).await?;
        if &upload.project != project {
            return Err(UploadRefused::NotFound(id.to_string()).into());
        }
        Ok(upload)
    }

    async fn unsent(&self, team: &TeamId, id: &UploadId) -> Result<Upload, UploadsError> {
        let found = self.store.get(team, id).await?.filter(|u| u.place == UploadPlace::ControlPlane);
        let upload = found.ok_or_else(|| UploadRefused::NotFound(id.to_string()))?;
        if upload.arrived {
            return Err(UploadRefused::Arrived(id.to_string()).into());
        }
        if self.clock.now().since(upload.created_at) >= SEND_WITHIN {
            return Err(UploadRefused::Late(id.to_string()).into());
        }
        Ok(upload)
    }

    /// Takes `archive` as the whole of `team`'s upload `id`, one the control plane keeps: within its 15 minutes, once,
    /// and only as it was made, its size and `digest` (the SHA-256 of what arrived, which the caller worked out).
    pub async fn receive(
        &self,
        team: &TeamId,
        id: &UploadId,
        archive: Vec<u8>,
        digest: &str,
    ) -> Result<Upload, UploadsError> {
        let upload = self.unsent(team, id).await?;
        let length = u64::try_from(archive.len()).unwrap_or(u64::MAX);
        if length != upload.bytes || digest != upload.sha256 {
            return Err(UploadRefused::Mismatch(id.to_string()).into());
        }
        if !self.store.hold(team, id, archive).await? {
            return Err(UploadRefused::Arrived(id.to_string()).into());
        }
        Ok(Upload { arrived: true, ..upload })
    }

    /// The upload `revision` of `project` was deployed from, if it was, and where its server fetches it: by a URL
    /// signed for an hour from the team's `bucket`, or from the control plane. One kept in a bucket the team has since
    /// let go of is fetched from the control plane too, which has nothing for it, so its build fails saying so.
    pub async fn for_build<B: BlobStore>(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        bucket: Option<&B>,
    ) -> Result<Option<(Upload, FetchFrom)>, UploadsError> {
        let Some(upload) = self.store.for_revision(project, revision).await? else { return Ok(None) };
        let from = match (upload.place, bucket) {
            (UploadPlace::Bucket, Some(bucket)) => {
                FetchFrom::Bucket(bucket.sign(SignedFor::Get, &upload.key(), FETCH_WITHIN, self.clock.now()))
            }
            _ => FetchFrom::ControlPlane,
        };
        Ok(Some((upload, from)))
    }

    /// The archive the control plane holds for `team`'s upload `id`, once it has arrived.
    pub async fn archive(&self, team: &TeamId, id: &UploadId) -> Result<Option<Vec<u8>>, UploadsError> {
        Ok(self.store.archive(team, id).await?)
    }

    /// Removes the upload `revision` of `project` was deployed from, if any, now that its build has ended.
    pub async fn ended<B: ObjectStore>(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        bucket: Option<&B>,
    ) -> Result<(), UploadsError> {
        match self.store.for_revision(project, revision).await? {
            Some(upload) => self.remove(&upload, bucket).await,
            None => Ok(()),
        }
    }

    /// The uploads due to go now whatever their builds are doing: an hour after they were made if nobody deployed
    /// them, a day if a deploy did and its build never said it ended. Each team's oldest first, so one team's many,
    /// or a bucket that lets go of nothing, never keep another's from being found.
    pub async fn stale(&self) -> Result<Vec<Upload>, UploadsError> {
        let now = self.clock.now();
        let made_before = |kept| now.minus(kept).plus(std::time::Duration::from_millis(1));
        let (undeployed, deployed) = (made_before(UNDEPLOYED_FOR), made_before(DEPLOYED_FOR));
        let due = self.store.due(undeployed, deployed, MOST_SWEPT_OF_A_TEAM, MOST_SWEPT).await?;
        Ok(due.into_iter().filter(|upload| upload.stale(now)).collect())
    }

    /// Removes `upload`: its object in the team's `bucket` first, then its record, with any archive the control plane
    /// held for it. A removal from the bucket that fails leaves the record, for the next pass of the sweep. A team
    /// that has let go of its bucket keeps what is in it.
    pub async fn remove<B: ObjectStore>(
        &self,
        upload: &Upload,
        bucket: Option<&B>,
    ) -> Result<(), UploadsError> {
        self.let_go(upload, bucket).await?;
        self.forget(upload).await
    }

    /// The first half of `remove`, which asks the team's `bucket` alone: `upload` is no longer in it.
    pub async fn let_go<B: ObjectStore>(
        &self,
        upload: &Upload,
        bucket: Option<&B>,
    ) -> Result<(), UploadsError> {
        if let (UploadPlace::Bucket, Some(bucket)) = (upload.place, bucket) {
            bucket.delete(&upload.key()).await?;
        }
        Ok(())
    }

    /// The second half of `remove`, which asks the store alone: the record of `upload` goes, with any archive held for
    /// it. Only ever after `let_go`, or what is left in the bucket has nothing to be found by (`FolderUpload.tla`,
    /// `must-fail-unordered`).
    pub async fn forget(&self, upload: &Upload) -> Result<(), UploadsError> {
        Ok(self.store.remove(&upload.team, &upload.id).await?)
    }

    /// Takes what was sent for `project`, just deleted, out of `team`'s `bucket`. The records stay for the sweep, which
    /// looks once nothing more can arrive: the URL an archive is sent to outlives its project by minutes.
    pub async fn empty<B: ObjectStore>(
        &self,
        team: &TeamId,
        project: &ProjectId,
        bucket: &B,
    ) -> Result<(), UploadsError> {
        for upload in self.store.list(team).await?.iter().filter(|u| &u.project == project) {
            bucket.delete(&upload.key()).await?;
        }
        Ok(())
    }
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// A deploy of `branch` from the folder uploaded as `id`: the upload's record is marked with the new revision by
    /// one compare-and-set, then the build is queued as any deploy's, with no commit. Refused for an upload that is
    /// another project's, not whole yet (the bucket's object is not its size; the control plane holds nothing for
    /// it), deployed already, or made more than 50 minutes ago.
    pub async fn deploy_upload<U: UploadStore + ?Sized, B: BlobStore>(
        &self,
        uploads: &U,
        project: &Project,
        branch: &str,
        id: &UploadId,
        bucket: Option<&B>,
    ) -> Result<(Revision, Job), UploadsError> {
        check(branch, None).map_err(DeployError::from)?;
        let now = self.clock.now();
        let missing = || UploadRefused::NotFound(id.to_string());
        let upload = uploads.get(&project.team, id).await?.ok_or_else(missing)?;
        upload.deployable_by(&project.id)?;
        upload.deployable_at(now)?;
        if upload.place == UploadPlace::Bucket && !whole_in(&upload, bucket).await? {
            return Err(UploadRefused::NotArrived(id.to_string()).into());
        }
        // Before the upload is marked: refused here, it can still be deployed once there is room.
        self.room_for(project).await?;
        let revision = self.deployments().next_id()?;
        let marked =
            uploads.deploy(&project.team, id, &project.id, &revision, Upload::made_since(now)).await?;
        if marked.is_none() {
            // Another request marked it first, or it went meanwhile: say which.
            let now_found = uploads.get(&project.team, id).await?.ok_or_else(missing)?;
            now_found.deployable_by(&project.id)?;
            return Err(UploadRefused::Expired(id.to_string()).into());
        }
        Ok(self.start_as(project, branch, None, revision, None, None).await?)
    }
}

/// Whether the team's `bucket` holds all of `upload`: an object at its key of its size.
async fn whole_in<B: BlobStore>(upload: &Upload, bucket: Option<&B>) -> Result<bool, StoreError> {
    let Some(bucket) = bucket else { return Ok(false) };
    let key = upload.key();
    let listed = bucket.list_sized(key.as_str(), 1).await?;
    Ok(listed.blobs.iter().any(|blob| blob.key == key && blob.size == upload.bytes))
}

#[cfg(test)]
#[path = "uploads_tests.rs"]
mod tests;
