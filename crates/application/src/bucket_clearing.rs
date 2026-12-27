//! What a team's bucket holds of deployments that are gone, deleted from it (decision 0258; `SweepReads`, `SweepClears` and
//! `SweepNotes` in `specs/tla/PreviewRemoval.tla`): each one's build and what its app cached, and nothing else. A server may
//! have been sending some of it as its deployment went, so it is looked for again a day after the first pass.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use weft_domain::kept::KeptObject;
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{BlobStore, BucketPasses, Clock, DeploymentStoreError, StoreError, Uncleared};

/// How long after the first pass over a deployment its last one is.
pub const LAST_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The most deployments of a team's one pass takes, and the most files their apps cached.
pub const MOST_DEPLOYMENTS: usize = 100;
pub const MOST_FILES: usize = 1000;

/// Each team's projects.
pub type TeamsProjects = BTreeMap<TeamId, Vec<ProjectId>>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClearingError {
    #[error(transparent)]
    Deployments(#[from] DeploymentStoreError),
    #[error(transparent)]
    Bucket(#[from] StoreError),
}

/// A team's bucket as a pass empties it. Whoever waits only so long for one has a type of its own for it.
pub trait Emptied: Send + Sync {
    /// Whether it holds nothing more of `one`, once at most `files` of what its app cached are deleted.
    fn let_go(
        &self,
        one: &Uncleared,
        files: &mut usize,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

#[derive(Debug)]
pub struct Clearing<'a, D: ?Sized, C: ?Sized> {
    pub deployments: &'a D,
    pub clock: &'a C,
}

impl<D: BucketPasses + ?Sized, C: Clock + ?Sized> Clearing<'_, D, C> {
    /// Those of a team's `projects`' deployments that a pass takes now.
    pub async fn waiting(&self, projects: &[ProjectId]) -> Result<Vec<Uncleared>, ClearingError> {
        let first_by: Timestamp = self.clock.now().minus(LAST_AFTER);
        Ok(self.deployments.uncleared(projects, first_by, MOST_DEPLOYMENTS).await?)
    }

    /// Those of `teams` for which `waiting` has something: one read for them all where it has nothing for any. A read gives
    /// so many deployments, which may all be one team's, so the teams it names none of are asked for again without those it
    /// does, until none is left that waits.
    pub async fn teams_waiting(&self, mut teams: TeamsProjects) -> Result<TeamsProjects, ClearingError> {
        let mut found = TeamsProjects::new();
        loop {
            let asked: Vec<ProjectId> = teams.values().flatten().cloned().collect();
            let waiting: BTreeSet<ProjectId> =
                self.waiting(&asked).await?.into_iter().map(|one| one.project).collect();
            let named = teams.extract_if(.., |_, its| its.iter().any(|project| waiting.contains(project)));
            let before = found.len();
            found.extend(named);
            if found.len() == before {
                return Ok(found);
            }
        }
    }

    /// Deletes what `bucket`, their team's, holds of the deployments `gone`, and notes each as it is done. One the bucket
    /// does not let go of is not noted, holds up none after it, and is what this says at the end.
    pub async fn clear<B: Emptied>(&self, bucket: &B, gone: &[Uncleared]) -> Result<(), ClearingError> {
        let (mut files, mut left) = (MOST_FILES, Ok(()));
        for one in gone {
            match bucket.let_go(one, &mut files).await {
                Ok(true) => self.deployments.note_pass(one, self.clock.now()).await?,
                // As many as one pass deletes: the next one goes on from there.
                Ok(false) => break,
                Err(error) => left = Err(error.into()),
            }
        }
        left
    }
}

impl<B: BlobStore> Emptied for B {
    async fn let_go(&self, one: &Uncleared, files: &mut usize) -> Result<bool, StoreError> {
        for own in KeptObject::each_of(&one.project, &one.revision) {
            let Some(folder) = own.folder() else {
                self.delete(&own.key()).await?;
                continue;
            };
            let listed = self.list_sized(&folder, *files).await?;
            // Whatever the bucket answers, nothing outside the folder it was asked for.
            for file in listed.blobs.iter().filter(|file| file.key.as_str().starts_with(&folder)) {
                self.delete(&file.key).await?;
                *files = files.saturating_sub(1);
            }
            if listed.more {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "bucket_clearing_tests.rs"]
mod tests;
