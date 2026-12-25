//! Which of many jobs' work is there already, and as which job (`JobQueue::there_already`): what `enqueue` asks for one.

use std::collections::BTreeMap;

use weft_domain::{Job, JobKind};
use weft_ports::JobQueueError;

use super::{read_job, unavailable};
use crate::rows::Columns as _;
use crate::{PgStores, readable};

/// Two reads in one, each through the unique index on its key (`work_key`'s, and `jobs_one_pending`, whose condition the
/// second names): one `OR` over both would read the whole table. Where both find a job, the one with the same key comes
/// last.
macro_rules! standing {
    () => {
        concat!(
            "WITH asked AS (SELECT * FROM unnest($1::text[], $2::text[]) AS a(asked_key, asked_pending)) SELECT ",
            columns!(),
            ", asked_key, false AS same FROM asked JOIN jobs ON pending_key = asked_pending \
             AND state IN ('queued', 'leased') UNION ALL SELECT ",
            columns!(),
            ", asked_key, true AS same FROM asked JOIN jobs ON work_key = asked_key ORDER BY same"
        )
    };
}

impl PgStores {
    /// A job that cannot be read is left out: `enqueue` then says so of it, as it does of any.
    pub(super) async fn standing_jobs(
        &self,
        work: &[&JobKind],
    ) -> Result<BTreeMap<String, Job>, JobQueueError> {
        let keys: Vec<String> = work.iter().map(|kind| kind.idempotency_key()).collect();
        let pending: Vec<Option<String>> = work.iter().map(|kind| kind.pending_key()).collect();
        let rows = sqlx::query(standing!())
            .bind(keys)
            .bind(pending)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        let read = readable(&rows, |row| {
            Ok::<_, JobQueueError>((row.column::<String>("asked_key").map_err(unavailable)?, read_job(row)?))
        });
        Ok(read.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    #[test]
    fn finds_each_job_through_the_index_on_its_key() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            // An empty table is read whole: that says nothing of what a full one does.
            sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN ", standing!()))
                .bind(vec!["rebuild:rev_1:s1:f1:1"])
                .bind(vec!["rebuild:rev_1:s1:f1"])
                .fetch_all(&mut *asked)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(plan.contains("jobs_one_pending") && plan.contains("jobs_work_key_key"), "{plan}");
            assert!(!plan.contains("Seq Scan"), "{plan}");
        });
    }
}
