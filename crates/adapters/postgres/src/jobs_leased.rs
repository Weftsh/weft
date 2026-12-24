//! The jobs a server holds a live lease of: which of a team's servers are at work (decision 0247).

use weft_domain::{Job, ProjectId, Timestamp};
use weft_ports::JobQueueError;

use super::{read_job, unavailable};
use crate::{PgStores, millis, readable};

/// Both states are named, though a lease alone would do: so the read is of the index of open jobs by project
/// (`jobs_open_by_project`), whose condition they are.
macro_rules! leased {
    () => {
        concat!(
            "SELECT ",
            columns!(),
            " FROM jobs WHERE project = ANY($1) AND state IN ('queued', 'leased') AND state = 'leased' \
             AND lease_until > $2 ORDER BY seq"
        )
    };
}

impl PgStores {
    pub(super) async fn leased_jobs(
        &self,
        projects: &[ProjectId],
        now: Timestamp,
    ) -> Result<Vec<Job>, JobQueueError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows = sqlx::query(leased!())
            .bind(projects)
            .bind(millis(now))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(&rows, read_job))
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    #[test]
    fn reads_who_is_at_work_through_the_index_of_open_jobs_by_project() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            // An empty table is read whole, and the leases of every team are few here: neither says what a full one does.
            for planner in ["SET enable_seqscan = off", "DROP INDEX jobs_leased_until"] {
                sqlx::query(planner).execute(&mut *asked).await.unwrap();
            }
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN ", leased!()))
                .bind(vec!["prj_1"])
                .bind(0_i64)
                .fetch_all(&mut *asked)
                .await
                .unwrap();
            assert!(plan.iter().any(|line| line.contains("jobs_open_by_project")), "{plan:?}");
        });
    }
}
