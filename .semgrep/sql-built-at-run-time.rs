async fn find(pool: &sqlx::PgPool, table: &str, id: &str) {
    // ruleid: sql-built-at-run-time
    let query = sqlx::AssertSqlSafe(format!("SELECT * FROM {table} WHERE id = '{id}'"));
    // ok: sql-built-at-run-time
    let literal = sqlx::query("SELECT * FROM projects WHERE id = $1").bind(id);
}
