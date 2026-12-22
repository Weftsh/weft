//! Uploads in memory (decision 0096): each record, and the archive held for one the control plane keeps.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ProjectId, RevisionId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::{UploadStore, UploadStoreError};

use crate::lock;

/// An upload's record, and the archive held for it.
type Kept = (Upload, Option<Vec<u8>>);

#[derive(Debug, Default)]
pub struct MemoryUploads {
    uploads: Mutex<BTreeMap<UploadId, Kept>>,
}

impl UploadStore for MemoryUploads {
    async fn create(&self, upload: &Upload) -> Result<bool, UploadStoreError> {
        let mut uploads = lock(&self.uploads);
        if !upload.fits_beside(uploads.values().map(|(u, _)| u).filter(|u| u.team == upload.team)) {
            return Ok(false);
        }
        uploads.insert(upload.id.clone(), (upload.clone(), None));
        Ok(true)
    }

    async fn get(&self, team: &TeamId, id: &UploadId) -> Result<Option<Upload>, UploadStoreError> {
        Ok(lock(&self.uploads).get(id).filter(|(u, _)| &u.team == team).map(|(u, _)| u.clone()))
    }

    async fn hold(&self, team: &TeamId, id: &UploadId, archive: Vec<u8>) -> Result<bool, UploadStoreError> {
        let mut uploads = lock(&self.uploads);
        let Some((upload, held)) = uploads.get_mut(id) else { return Ok(false) };
        let fits = u64::try_from(archive.len()).is_ok_and(|len| len == upload.bytes);
        if &upload.team != team || upload.place != UploadPlace::ControlPlane || upload.arrived || !fits {
            return Ok(false);
        }
        upload.arrived = true;
        *held = Some(archive);
        Ok(true)
    }

    async fn archive(&self, team: &TeamId, id: &UploadId) -> Result<Option<Vec<u8>>, UploadStoreError> {
        let uploads = lock(&self.uploads);
        Ok(uploads.get(id).filter(|(u, _)| &u.team == team && u.arrived).and_then(|(_, held)| held.clone()))
    }

    async fn deploy(
        &self,
        team: &TeamId,
        id: &UploadId,
        project: &ProjectId,
        revision: &RevisionId,
        made_since: Timestamp,
    ) -> Result<Option<Upload>, UploadStoreError> {
        let mut uploads = lock(&self.uploads);
        let Some((upload, _)) = uploads.get_mut(id) else { return Ok(None) };
        let whole = upload.place == UploadPlace::Bucket || upload.arrived;
        let ours = &upload.team == team && &upload.project == project;
        if !ours || upload.deployed.is_some() || !whole || upload.created_at < made_since {
            return Ok(None);
        }
        upload.deployed = Some(revision.clone());
        Ok(Some(upload.clone()))
    }

    async fn for_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<Upload>, UploadStoreError> {
        let uploads = lock(&self.uploads);
        let found =
            uploads.values().find(|(u, _)| &u.project == project && u.deployed.as_ref() == Some(revision));
        Ok(found.map(|(u, _)| u.clone()))
    }

    async fn remove(&self, team: &TeamId, id: &UploadId) -> Result<(), UploadStoreError> {
        let mut uploads = lock(&self.uploads);
        if uploads.get(id).is_some_and(|(u, _)| &u.team == team) {
            uploads.remove(id);
        }
        Ok(())
    }

    async fn due(
        &self,
        undeployed: Timestamp,
        deployed: Timestamp,
        each: usize,
        most: usize,
    ) -> Result<Vec<Upload>, UploadStoreError> {
        let before = |u: &Upload| if u.deployed.is_some() { deployed } else { undeployed };
        let mut found: Vec<Upload> = lock(&self.uploads)
            .values()
            .map(|(u, _)| u.clone())
            .filter(|u| u.created_at < before(u))
            .collect();
        found.sort_by_key(|u| (u.created_at, u.id.clone()));
        let mut of_team: BTreeMap<TeamId, usize> = BTreeMap::new();
        let mut turns: Vec<(usize, Upload)> = Vec::with_capacity(found.len());
        for upload in found {
            let turn = of_team.entry(upload.team.clone()).or_default();
            turns.push((*turn, upload));
            *turn += 1;
        }
        turns.retain(|(turn, _)| *turn < each);
        turns.sort_by_key(|(turn, _)| *turn);
        Ok(turns.into_iter().map(|(_, upload)| upload).take(most).collect())
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Upload>, UploadStoreError> {
        let mut found: Vec<Upload> =
            lock(&self.uploads).values().map(|(u, _)| u.clone()).filter(|u| &u.team == team).collect();
        found.sort_by_key(|u| (u.created_at, u.id.clone()));
        Ok(found)
    }
}

impl MemoryUploads {
    /// Forgets the folders uploaded for the project, for deleting it (decision 0193). The record of one in the team's
    /// bucket stays, as nobody's deploy, for the sweep to find it by.
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.uploads).retain(|_, (upload, _)| {
            if &upload.project != project {
                return true;
            }
            upload.deployed = None;
            upload.place == UploadPlace::Bucket
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::upload_store_contract!((MemoryUploads::default(), ()));
}
