//! Of a deploy's own job and its prebuild (decision 0094), one at a time is handed out. The two are two rows, so a claim of
//! either locks both, the deploy's first: whoever comes second waits for the first to commit, and then sees what it took.

use std::collections::BTreeMap;

use sqlx::{Postgres, Transaction};
use weft_domain::{
    Job, JobId, LeaseError, Prebuild, ProjectId, RevisionId, ServerId, Timestamp, deploy_key, prebuild_key,
};
use weft_ports::JobQueueError;

use super::{read_job, unavailable};
use crate::{PgStores, readable};

/// The job queued under a key, its row locked until the transaction that takes it ends.
pub(crate) const LOCKED_BY_KEY: &str =
    concat!("SELECT ", columns!(), " FROM jobs WHERE work_key = $1 FOR UPDATE");

/// The jobs queued under the keys `$1` for the projects `$2`.
pub(crate) const BY_KEYS: &str =
    concat!("SELECT ", columns!(), " FROM jobs WHERE work_key = ANY($1) AND project = ANY($2)");

impl PgStores {
    /// `candidate` as it stands now, and the job beside it, both locked until `tx` ends. A job that has none beside it is
    /// not found while another transaction holds it: that one is taking it, or ending it.
    pub(super) async fn locked_with_beside(
        tx: &mut Transaction<'_, Postgres>,
        candidate: &Job,
    ) -> Result<(Option<Job>, Option<Job>), JobQueueError> {
        if candidate.kind.beside().is_none() {
            let row = sqlx::query(concat!(
                "SELECT ",
                columns!(),
                " FROM jobs WHERE id = $1 FOR UPDATE SKIP LOCKED"
            ))
            .bind(candidate.id.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
            return Ok((readable(&row, read_job).pop(), None));
        }
        // Two statements, never one: the second then sees a prebuild that was queued while the first waited.
        let deploy = Self::locked(tx, &deploy_key(candidate.kind.revision())).await?;
        let prebuild = Self::locked(tx, &prebuild_key(candidate.kind.revision())).await?;
        Ok(if candidate.kind.is_ahead() { (prebuild, deploy) } else { (deploy, prebuild) })
    }

    /// The job queued under `key`, once no other transaction holds it: each holds one for a few statements only.
    async fn locked(tx: &mut Transaction<'_, Postgres>, key: &str) -> Result<Option<Job>, JobQueueError> {
        let row =
            sqlx::query(LOCKED_BY_KEY).bind(key).fetch_optional(&mut **tx).await.map_err(unavailable)?;
        Ok(readable(&row, read_job).pop())
    }

    pub(super) async fn close_job(
        &self,
        id: &JobId,
        server: &ServerId,
        now: Timestamp,
        outcome: Result<(), String>,
    ) -> Result<Option<Job>, JobQueueError> {
        match self.change(id, now, |job| Ok(job.lease.close(server, now, outcome)?)).await {
            Ok(closed) => Ok(Some(closed)),
            Err(JobQueueError::Lease(LeaseError::NotClaimable) | JobQueueError::UnknownJob(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn prebuilds_of(
        &self,
        projects: &[ProjectId],
        revisions: &[RevisionId],
        now: Timestamp,
    ) -> Result<BTreeMap<RevisionId, Prebuild>, JobQueueError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let keys: Vec<String> = revisions.iter().map(prebuild_key).collect();
        let rows = sqlx::query(BY_KEYS)
            .bind(keys)
            .bind(projects)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        let found = readable(&rows, read_job);
        Ok(found.iter().map(|job| (job.kind.revision().clone(), Prebuild::of(job, now))).collect())
    }
}
