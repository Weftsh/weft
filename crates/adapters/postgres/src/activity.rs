//! `ActivityStore` on Postgres: an append-only table, each team's entries read newest first.

use sqlx::PgExecutor;
use weft_domain::{Activity, TeamId, Timestamp, without_nul};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::{PgStores, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> ActivityStoreError {
    ActivityStoreError::Unavailable(error.to_string())
}

pub(crate) const LOG: &str =
    "INSERT INTO activity (team, at, by_whom, what, why, done) VALUES ($1, $2, $3, $4, $5, $6)";

/// Writes `entry` in its team's log, through the pool or in a transaction with what it tells of.
pub(crate) async fn log(to: impl PgExecutor<'_>, entry: &Activity) -> Result<(), sqlx::Error> {
    sqlx::query(LOG)
        .bind(entry.team.as_str())
        .bind(millis(entry.at))
        .bind(&entry.by)
        .bind(without_nul(&entry.what))
        .bind(without_nul(&entry.why))
        .bind(entry.done)
        .execute(to)
        .await?;
    Ok(())
}

/// Each team's newest are found by its own way back through `activity_by_team`, which can stop at the limit: numbering
/// every entry would go through the whole of every team's log.
macro_rules! recent_by_of {
    () => {
        "SELECT newest.team, at, by_whom, what, why, done \
         FROM (SELECT DISTINCT unnest($1::text[]) AS team) AS asked CROSS JOIN LATERAL \
         (SELECT * FROM activity WHERE team = asked.team AND by_whom = $2 ORDER BY seq DESC LIMIT $3) AS newest \
         ORDER BY newest.team COLLATE \"C\", seq DESC"
    };
}

impl ActivityStore for PgStores {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        log(&self.pool, &entry).await.map_err(unavailable)
    }

    async fn recent_by(
        &self,
        team: &TeamId,
        by: &str,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM activity WHERE team = $1 AND by_whom = $2 \
             ORDER BY seq DESC LIMIT $3",
        )
        .bind(team.as_str())
        .bind(by)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent_by_of(
        &self,
        teams: &[TeamId],
        by: &str,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
        let rows: Vec<Row> = sqlx::query_as(recent_by_of!())
            .bind(&ids)
            .bind(by)
            .bind(i64::try_from(limit).unwrap_or(i64::MAX))
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent_done_and_not(
        &self,
        team: &TeamId,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM ( \
             (SELECT * FROM activity WHERE team = $1 AND done ORDER BY seq DESC LIMIT $2) UNION ALL \
             (SELECT * FROM activity WHERE team = $1 AND NOT done ORDER BY seq DESC LIMIT $2)) AS both_kinds \
             ORDER BY seq DESC",
        )
        .bind(team.as_str())
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }

    async fn recent(&self, team: &TeamId, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, at, by_whom, what, why, done FROM activity WHERE team = $1 ORDER BY seq DESC LIMIT $2",
        )
        .bind(team.as_str())
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(entries(rows))
    }
}

type Row = (String, i64, String, String, String, bool);

fn entries(rows: Vec<Row>) -> Vec<Activity> {
    crate::readable(rows, |(team, at, by, what, why, done)| {
        let team = TeamId::parse(&team).map_err(|e| crate::corrupt("activity", &e))?;
        Ok::<_, String>(Activity { team, at: at_of(at), by, what, why, done })
    })
}

fn at_of(millis: i64) -> Timestamp {
    timestamp(millis)
}

#[cfg(test)]
mod tests {
    use crate::tests::{fresh, run};

    /// 200 teams with 500 entries each, every other one the autoscaler's.
    #[test]
    fn reads_each_teams_newest_through_the_index_on_its_log_and_never_the_whole_of_it() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            let filled = "INSERT INTO activity (team, at, by_whom, what, why, done) \
                          SELECT 'team_' || n % 200, n, CASE WHEN n / 200 % 2 = 0 THEN 'autoscaler' ELSE 'octocat' END, \
                          'added srv_' || n, 'because', true FROM generate_series(1, 100000) AS n";
            assert_eq!(sqlx::query(filled).execute(&mut *asked).await.unwrap().rows_affected(), 100_000);
            sqlx::query("ANALYZE activity").execute(&mut *asked).await.unwrap();
            let teams: Vec<String> = (0..200).map(|n| format!("team_{n}")).collect();
            let plan: Vec<String> =
                sqlx::query_scalar(concat!("EXPLAIN (ANALYZE, BUFFERS) ", recent_by_of!()))
                    .bind(&teams)
                    .bind("autoscaler")
                    .bind(50_i64)
                    .fetch_all(&mut *asked)
                    .await
                    .unwrap();
            let plan = plan.join("\n");
            println!("{plan}");
            assert!(plan.contains("Index Scan Backward using activity_by_team"), "{plan}");
            assert!(!plan.contains("Seq Scan"), "{plan}");
        });
    }
}
