//! The key teams' ids in product analytics are made with (decision 0028), and the query an operator finds a team's by.

use weft_domain::{GitHubLogin, Member, TeamId, Timestamp};
use weft_ports::AccountStore;

use super::{fresh, reconnect, run};

#[test]
fn the_key_is_made_once_and_every_start_reads_the_same() {
    run(async {
        let (stores, ()) = fresh().await;
        let key = stores.analytics_key().await.unwrap();
        assert_eq!(key.len(), 36, "a random UUID");
        assert_eq!(reconnect(&stores).await.analytics_key().await.unwrap(), key);
        let (another, ()) = fresh().await;
        assert_ne!(another.analytics_key().await.unwrap(), key, "each database has its own");
    });
}

#[test]
fn a_second_key_is_refused() {
    run(async {
        let (stores, ()) = fresh().await;
        for second in [
            "INSERT INTO analytics_key (key) VALUES ('another')",
            "INSERT INTO analytics_key (one, key) VALUES (false, 'another')",
        ] {
            assert!(sqlx::query(second).execute(&stores.pool).await.is_err(), "{second}");
        }
    });
}

/// The query as `docs/self-hosting.md` has it. The control plane's `analytics_id` tests make the same id of the same key
/// and team.
#[test]
fn the_query_in_the_guide_gives_the_id_the_control_plane_makes() {
    let guide = include_str!("../../../../docs/self-hosting.md");
    let from = guide.find("SELECT DISTINCT team, 'anon_'").expect("the query in docs/self-hosting.md");
    let query = guide[from..].split("```").next().unwrap();
    run(async {
        let (stores, ()) = fresh().await;
        sqlx::query("UPDATE analytics_key SET key = '00000000-0000-4000-8000-000000000001'")
            .execute(&stores.pool)
            .await
            .unwrap();
        let team = TeamId::parse("team_gh_alice").unwrap();
        for login in ["alice", "bob"] {
            let login = GitHubLogin::parse(login).unwrap();
            let member = Member { login, github_id: None, added_at: Timestamp::from_millis(5) };
            stores.add_member(&team, member).await.unwrap();
        }
        let listed: Vec<(String, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(query)).fetch_all(&stores.pool).await.unwrap();
        assert_eq!(listed, [("team_gh_alice".to_owned(), "anon_faba32f2f6a3989a24b65c06".to_owned())]);
    });
}
