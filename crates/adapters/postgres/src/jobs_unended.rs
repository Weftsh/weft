//! The deploys' own builds that may still end their deployments (`JobQueue::unended`): those that wait or run, and those
//! that ended with nobody told yet (`jobs_told.rs`).

use weft_domain::{Job, ProjectId};
use weft_ports::JobQueueError;

use super::{read_job, unavailable};
use crate::{PgStores, readable};

/// Two reads in one, each through the partial index whose condition it names (`jobs_open_by_project`, `jobs_untold`): a
/// project's builds that ended and were told, which are most of them, are not looked at.
macro_rules! unended {
    () => {
        concat!(
            "SELECT ",
            columns!(),
            ", seq FROM jobs WHERE project = ANY($1) AND state IN ('queued', 'leased') \
             AND kind = 'build' AND rebuild_server IS NULL AND NOT ahead UNION ALL SELECT ",
            columns!(),
            ", seq FROM jobs WHERE project = ANY($1) AND untold_since IS NOT NULL \
             AND state NOT IN ('queued', 'leased') ORDER BY seq"
        )
    };
}

pub(crate) const UNENDED: &str = unended!();

impl PgStores {
    pub(super) async fn unended_jobs(&self, projects: &[ProjectId]) -> Result<Vec<Job>, JobQueueError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows = sqlx::query(UNENDED).bind(projects).fetch_all(&self.pool).await.map_err(unavailable)?;
        Ok(readable(&rows, read_job))
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    #[test]
    fn reads_no_build_that_ended_and_was_told() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            // An empty table is read whole: that says nothing of what a full one does.
            sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN ", unended!()))
                .bind(vec!["prj_1"])
                .fetch_all(&mut *asked)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(plan.contains("jobs_open_") && plan.contains("jobs_untold"), "{plan}");
            assert!(!plan.contains("Seq Scan"), "{plan}");
        });
    }
}
