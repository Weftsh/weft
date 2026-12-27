//! The passes over the teams' buckets on Postgres (decision 0258; `specs/tla/PreviewRemoval.tla`).

use weft_domain::{ProjectId, RevisionId, Timestamp};
use weft_ports::{BucketPasses, DeploymentStoreError, Uncleared};

use crate::deployments_row::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// One statement sees one moment, so no removal or promote comes between what was removed and what production keeps.
/// `+ 0` keeps Postgres from the index of every deployment's `seq`: nearly always none waits, and it would go through all.
macro_rules! uncleared {
    () => {
        "SELECT r.project, r.id, r.bucket_first_at FROM revisions r LEFT JOIN aliases a ON a.project = r.project \
         WHERE r.project = ANY($1) AND r.removed_at IS NOT NULL AND r.bucket_last_at IS NULL \
         AND (r.bucket_first_at IS NULL OR r.bucket_first_at <= $2) \
         AND a.current IS DISTINCT FROM r.id AND r.id <> ALL (COALESCE(a.previous, '{}')) ORDER BY r.seq + 0 LIMIT $3"
    };
}

impl BucketPasses for PgStores {
    async fn uncleared(
        &self,
        projects: &[ProjectId],
        first_by: Timestamp,
        most: usize,
    ) -> Result<Vec<Uncleared>, DeploymentStoreError> {
        let projects: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<(String, String, Option<i64>)> = sqlx::query_as(uncleared!())
            .bind(projects)
            .bind(millis(first_by))
            .bind(i64::try_from(most).unwrap_or(i64::MAX))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(readable(rows, |(project, id, first)| {
            let project = ProjectId::parse(&project).map_err(|e| corrupt("revisions", e))?;
            let revision = RevisionId::parse(&id).map_err(|e| corrupt("revisions", e))?;
            Ok::<_, String>(Uncleared { project, revision, first: first.map(timestamp) })
        }))
    }

    async fn note_pass(&self, of: &Uncleared, now: Timestamp) -> Result<(), DeploymentStoreError> {
        sqlx::query(
            "UPDATE revisions SET bucket_first_at = COALESCE(bucket_first_at, $4), \
             bucket_last_at = CASE WHEN bucket_first_at IS NOT NULL THEN $4 END \
             WHERE id = $1 AND project = $2 AND bucket_first_at IS NOT DISTINCT FROM $3 AND bucket_last_at IS NULL",
        )
        .bind(of.revision.as_str())
        .bind(of.project.as_str())
        .bind(of.first.map(millis))
        .bind(millis(now))
        .execute(&self.pool)
        .await
        .map(|_| ())
        .map_err(unavailable)
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    #[test]
    fn finds_what_waits_for_a_pass_through_an_index_of_nothing_else() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            // An empty table is read whole: that says nothing of what a full one does.
            sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN ", uncleared!()))
                .bind(vec!["prj_a"])
                .bind(1_i64)
                .bind(1_i64)
                .fetch_all(&mut *asked)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(plan.contains("revisions_uncleared") && !plan.contains("Seq Scan"), "{plan}");
        });
    }

    /// One read asks for every team's projects. `ORDER BY r.seq` alone made Postgres go through every deployment ever made,
    /// in that order, for the few that wait.
    #[test]
    fn finds_what_waits_among_every_teams_projects_without_going_through_all_their_deployments() {
        run(async {
            let (stores, ()) = fresh().await;
            // 200 projects of 100 deployments each, 1 in 20 of them removed and cleared: none waits.
            for statement in [
                "INSERT INTO revisions (id, project, branch, status, created_at, environment, \
                 removed_at, bucket_first_at, bucket_last_at) \
                 SELECT 'rev_' || p || '_' || n, 'prj_' || p, 'b' || n, 'ready', 1, 'preview', gone, gone, gone \
                 FROM generate_series(1, 200) p, generate_series(1, 100) n, \
                 LATERAL (SELECT CASE WHEN n % 20 = 0 THEN 1 END AS gone) g",
                "ANALYZE revisions",
            ] {
                sqlx::query(statement).execute(&stores.pool).await.unwrap();
            }
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN ", uncleared!()))
                .bind((1..=200).map(|p| format!("prj_{p}")).collect::<Vec<_>>())
                .bind(1_i64)
                .bind(100_i64)
                .fetch_all(&stores.pool)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(plan.contains("revisions_uncleared") && !plan.contains("revisions_seq_key"), "{plan}");
        });
    }
}
