async fn prune(tx: &mut sqlx::PgConnection, project: &str, day: i64, now: i64) {
    sqlx::query(
        // ruleid: sql-pruned-by-a-kept-row
        "DELETE FROM metric_minutes WHERE project = $1 AND minute < \
         (SELECT max(minute) FROM metric_minutes WHERE project = $1) - $2",
    )
    .bind(project)
    .bind(day)
    .execute(&mut *tx)
    .await;
    // ok: sql-pruned-by-a-kept-row
    sqlx::query("DELETE FROM metric_minutes WHERE project = $1 AND minute < $2").bind(project).bind(now - day);
    // ok: sql-pruned-by-a-kept-row
    sqlx::query("DELETE FROM log_lines WHERE project = $1 AND seq <= (SELECT seq FROM log_lines ORDER BY seq DESC)");
}
