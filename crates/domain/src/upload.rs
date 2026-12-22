//! A folder uploaded to deploy (decision 0096): the archive the CLI packed, where it went (the team's bucket, or the
//! control plane when the team has none), and the rules a deploy of it follows. One upload is one project's and one
//! deploy's; it goes once its build is over, or an hour after it was made if nobody deployed it.

use std::time::Duration;

use crate::{BucketArea, ObjectKey, ProjectId, RevisionId, TeamId, Timestamp, UploadId};

/// The most a packed folder may be: larger is refused before anything is sent.
pub const MOST_PACKED: u64 = 100 * 1024 * 1024;
/// The most a server unpacks from one archive, in bytes and in entries, so a small archive cannot fill it.
pub const MOST_UNPACKED: u64 = 1024 * 1024 * 1024;
pub const MOST_ENTRIES: u64 = 100_000;
/// How long the URL an upload is sent to works.
pub const SEND_WITHIN: Duration = Duration::from_secs(15 * 60);
/// How long the server that builds an upload has to fetch it by the URL it is handed.
pub const FETCH_WITHIN: Duration = Duration::from_secs(60 * 60);
/// How long after it was made an upload may be deployed: well within `UNDEPLOYED_FOR`, so the sweep never takes the
/// archive of an upload a deploy has just marked, even on control planes whose clocks differ by minutes.
pub const DEPLOY_WITHIN: Duration = Duration::from_secs(50 * 60);
/// An upload nobody deployed goes this long after it was made.
pub const UNDEPLOYED_FOR: Duration = Duration::from_secs(60 * 60);
/// A deployed upload whose build never said it ended (its leases ran out) goes this long after it was made.
pub const DEPLOYED_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// The most folders the control plane keeps of one team at once, for a team with no bucket, and the most they may come
/// to together: what one team may take of the database every team shares. Each goes once its build has ended.
pub const MOST_HELD: u32 = 20;
pub const MOST_HELD_BYTES: u64 = 5 * MOST_PACKED;

/// Where an upload's archive is kept until its build is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadPlace {
    /// The team's own bucket, under `uploads/`: the bytes never pass through the control plane.
    Bucket,
    /// The control plane, for a team with no bucket: held only until its build is over.
    ControlPlane,
}

impl UploadPlace {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bucket => "bucket",
            Self::ControlPlane => "control-plane",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Self::Bucket, Self::ControlPlane].into_iter().find(|place| place.name() == name)
    }
}

/// A folder's archive, as the control plane records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub id: UploadId,
    pub team: TeamId,
    pub project: ProjectId,
    /// The archive's size in bytes, as the CLI packed it.
    pub bytes: u64,
    /// Its SHA-256, 64 lowercase hex digits: what every place it reaches checks it against.
    pub sha256: String,
    pub place: UploadPlace,
    /// Whether all of it has reached the control plane, checked against `bytes` and `sha256`; only ever true for an
    /// upload kept there. A bucket's object is checked against `bytes` as it is deployed.
    pub arrived: bool,
    /// The deployment made from it, once one was.
    pub deployed: Option<RevisionId>,
    pub created_at: Timestamp,
}

/// Why an upload cannot be made or deployed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadRefused {
    #[error(
        "the folder packs to {0} bytes, over the {MOST_PACKED} a deploy may send: leave out what the app does not need to build (in a git checkout, add it to .gitignore)"
    )]
    TooLarge(u64),
    #[error("an upload's sha256 is 64 lowercase hex digits")]
    Digest,
    #[error("an empty archive is not a folder: pack the folder with `weft deploy <project> --folder <dir>`")]
    Empty,
    #[error(
        "no upload {0} for this project: upload the folder again with `weft deploy <project> --folder <dir>`"
    )]
    NotFound(String),
    #[error("upload {0} has not arrived whole yet: send all of it to the URL it was given, then deploy it")]
    NotArrived(String),
    #[error("upload {0} was deployed already, as {1}: one upload is one deploy, so upload the folder again")]
    Deployed(String, String),
    #[error("a deploy is either a commit or an upload, never both")]
    CommitAndUpload,
    #[error("upload {0} has arrived already: one upload is sent once")]
    Arrived(String),
    #[error("the 15 minutes to send upload {0} in have run out: upload the folder again")]
    Late(String),
    #[error("what arrived is not upload {0}: its size or sha256 is not what the upload was made for")]
    Mismatch(String),
    #[error("upload {0} was made too long ago to deploy (within 50 minutes): upload the folder again")]
    Expired(String),
    #[error(
        "the control plane keeps at most {MOST_HELD} folders of a team at once, and 500 MB of them together: \
         each goes once its build has ended, so wait for those of this team, or send folders to a bucket of its own, \
         which has no such limit (`weft storage connect`)"
    )]
    TooManyHeld,
}

impl Upload {
    /// Checks what the CLI says of an archive before any of it is sent: its size and its digest.
    pub fn check(bytes: u64, sha256: &str) -> Result<(), UploadRefused> {
        if bytes == 0 {
            return Err(UploadRefused::Empty);
        }
        if bytes > MOST_PACKED {
            return Err(UploadRefused::TooLarge(bytes));
        }
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err(UploadRefused::Digest);
        }
        Ok(())
    }

    /// Whether the control plane may keep it beside the `held` it already counts of its team as it is made: those that
    /// arrived, and those whose archive may still arrive. One in the team's bucket takes nothing here.
    pub fn fits_beside<'a>(&self, held: impl IntoIterator<Item = &'a Self>) -> bool {
        if self.place == UploadPlace::Bucket {
            return true;
        }
        let counted = held.into_iter().filter(|other| {
            let may_arrive = self.created_at.since(other.created_at) < SEND_WITHIN;
            other.place == UploadPlace::ControlPlane && (other.arrived || may_arrive)
        });
        let (count, bytes) = counted
            .fold((0u32, 0u64), |(n, sum), other| (n.saturating_add(1), sum.saturating_add(other.bytes)));
        count < MOST_HELD && bytes.saturating_add(self.bytes) <= MOST_HELD_BYTES
    }

    /// Its key in the team's bucket: `uploads/<project>/<upload>.tar.gz`. Both parts are ids, so always a key.
    pub fn key(&self) -> ObjectKey {
        let path = format!("{}{}/{}.tar.gz", BucketArea::Uploads.prefix(), self.project, self.id);
        ObjectKey::trusted(path)
    }

    /// Whether `project` may deploy it now: its own, whole, and never deployed.
    pub fn deployable_by(&self, project: &ProjectId) -> Result<(), UploadRefused> {
        if &self.project != project {
            return Err(UploadRefused::NotFound(self.id.to_string()));
        }
        if let Some(revision) = &self.deployed {
            return Err(UploadRefused::Deployed(self.id.to_string(), revision.to_string()));
        }
        if self.place == UploadPlace::ControlPlane && !self.arrived {
            return Err(UploadRefused::NotArrived(self.id.to_string()));
        }
        Ok(())
    }

    /// Whether it may still be deployed at `now`: within `DEPLOY_WITHIN` of being made.
    pub fn deployable_at(&self, now: Timestamp) -> Result<(), UploadRefused> {
        if now.since(self.created_at) >= DEPLOY_WITHIN {
            return Err(UploadRefused::Expired(self.id.to_string()));
        }
        Ok(())
    }

    /// The earliest an upload may have been made to be deployed at `now`: what a deploy's compare-and-set holds it to.
    pub fn made_since(now: Timestamp) -> Timestamp {
        now.minus(DEPLOY_WITHIN).plus(Duration::from_millis(1))
    }

    /// Whether it is due to go at `now` whatever its build is doing: an hour after it was made if nobody deployed
    /// it, a day if a deploy did and its build never said it ended.
    pub fn stale(&self, now: Timestamp) -> bool {
        let kept = if self.deployed.is_some() { DEPLOYED_FOR } else { UNDEPLOYED_FOR };
        now.since(self.created_at) >= kept
    }
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;
