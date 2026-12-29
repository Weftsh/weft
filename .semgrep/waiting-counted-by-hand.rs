async fn until_waiting<T>(stores: &PgStores, many: i64, ends: &tokio::task::JoinHandle<T>) {
    // ruleid: waiting-counted-by-hand
    let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
    while !ends.is_finished()
        && sqlx::query_scalar::<_, i64>(waiting).fetch_one(&stores.pool).await.unwrap() < many
    {
        tokio::task::yield_now().await;
    }
}

async fn until_one_waits(stores: &PgStores) {
    let waits = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() \
                 // ruleid: waiting-counted-by-hand
                 AND wait_event_type = 'Lock')";
    while !sqlx::query_scalar::<_, bool>(waits).fetch_one(&stores.pool).await.unwrap() {}
}

async fn on_a_row(stores: &PgStores) -> i64 {
    // ruleid: waiting-counted-by-hand
    sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE wait_event IN ('tuple', 'transactionid')")
        .fetch_one(&stores.pool)
        .await
        .unwrap()
}

async fn counted(stores: &PgStores, stopping: &tokio::task::JoinHandle<Stopping>) {
    // ok: waiting-counted-by-hand
    until_waiting(stores, 1, stopping).await;
}

async fn processes(connection: &mut PgConnection, name: &str) -> Vec<i32> {
    // ok: waiting-counted-by-hand
    sqlx::query_scalar("SELECT pid FROM pg_stat_activity WHERE datname = $1").bind(name).fetch_all(connection).await.unwrap()
}
