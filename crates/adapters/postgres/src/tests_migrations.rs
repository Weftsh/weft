//! The migrations as one run: applied once, and what they leave behind them.

use super::{fresh, reconnect, run};
use crate::migrate;

#[test]
fn migrates_once_however_often_it_connects() {
    run(async {
        let (stores, ()) = fresh().await;
        reconnect(&stores).await;
        let (applied,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM weft_migrations").fetch_one(&stores.pool).await.unwrap();
        assert_eq!(usize::try_from(applied).unwrap(), migrate::COUNT);
    });
}

/// The table of cloud accounts from before they were a team's held a copy of each token, sealed under the secret key;
/// once accounts moved, nothing read it, and a change of the key would have left those copies under the old one.
#[test]
fn keeps_no_copy_of_a_cloud_token_from_before_accounts_were_a_teams() {
    run(async {
        let (stores, ()) = fresh().await;
        let (found,): (Option<String>,) = sqlx::query_as("SELECT to_regclass('cloud_accounts')::text")
            .fetch_one(&stores.pool)
            .await
            .unwrap();
        assert_eq!(found, None);
    });
}
