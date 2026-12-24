//! People on Postgres (decision 0219): what the upgrade makes of members and sessions from the
//! release before, and what one process of that release may still write beside this one.

use weft_domain::{ApiToken, GitHubAccount, GitHubLogin, ProjectId, TeamId, Timestamp};
use weft_ports::{AccountStore, Removal};

use super::{empty, fresh, run};
use crate::connections::Connections;
use crate::members::remove_unless_last;
use crate::{PgStores, migrate};

fn account(id: u64, login: &str) -> GitHubAccount {
    GitHubAccount::new(id, GitHubLogin::parse(login).unwrap())
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

async fn sql(pool: &Connections, statements: &[&'static str]) {
    for statement in statements {
        sqlx::query(*statement).execute(pool).await.unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
}

async fn teams(stores: &PgStores, of: &GitHubAccount) -> Vec<String> {
    stores.memberships(of).await.unwrap().into_iter().map(|on| on.team.to_string()).collect()
}

/// Every member of a running control plane is on their team after the upgrade, as the account that had the login when
/// they were added, and whoever has taken a login since is on none.
///
/// A session lasts 43,200,000 ms, so one that ends at 43,200,100 began at 100.
#[test]
fn an_upgrade_knows_whose_each_login_was_from_the_sessions_kept() {
    run(async {
        let url = empty().await;
        let pool = Connections::to(&url).await;
        migrate::migrate_before(&pool, "people_by_github_account").await;
        sql(
            &pool,
            &[
                "INSERT INTO members (team, login, added_at) VALUES ('team_gh_alice', 'alice', 1), \
                 ('team_default', 'hubot', 2), ('team_default', 'monalisa', 3), \
                 ('team_default', 'bob', 43200500), ('team_gh_old', 'old', 4), ('team_guest', 'old', 5), \
                 ('team_gh_new', 'new', 43200900), ('team_gh_moved', 'moved', 4)",
                "INSERT INTO sessions (digest, github_id, login, name, orgs, teams, until) VALUES \
                 ('d1', 7, 'alice', NULL, '{}', '{}', 43200100), ('d2', 9, 'alice', NULL, '{}', '{}', 43200200), \
                 ('d3', 7, 'alice', NULL, '{}', '{}', 43200150), ('d4', 8, 'hubot', NULL, '{}', '{}', 43200090), \
                 ('d5', 20, 'bob', NULL, '{}', '{}', 43200100), ('d6', 21, 'bob', NULL, '{}', '{}', 86400400), \
                 ('d7', 22, 'bob', NULL, '{}', '{}', 86400600), ('d8', 30, 'old', NULL, '{}', '{}', 43200003), \
                 ('d9', 30, 'new', NULL, '{}', '{}', 86400800), \
                 ('d10', 31, 'moved', NULL, '{}', '{}', 43200003), \
                 ('d11', 31, 'elsewhere', NULL, '{}', '{}', 86400800)",
                "INSERT INTO projects (id, team, name, repo, created_at, access_grantees) VALUES \
                 ('prj_shop', 'team_default', 'shop', 'acme/shop', 1, 'org:acme user:alice user:nobody-yet')",
                // A member's token, the operator's for an agent, and one of somebody removed since.
                "INSERT INTO api_tokens (id, digest, login, created_at, team) VALUES \
                 ('tok_1', 't1', 'hubot', 1, 'team_default'), ('tok_3', 't3', 'gone', 1, 'team_default')",
                "INSERT INTO api_tokens (id, digest, login, created_at, agent_name, agent_project, agent_reach, \
                 expires_at, team) VALUES ('tok_2', 't2', NULL, 1, 'ci', 'shop', 'previews', 5, 'team_default')",
            ],
        )
        .await;
        let stores = PgStores::connect(&url).await.unwrap();
        assert_eq!(teams(&stores, &account(7, "alice")).await, ["team_gh_alice"]);
        assert_eq!(teams(&stores, &account(9, "alice")).await, [""; 0], "it took the login later");
        assert_eq!(teams(&stores, &account(8, "hubot")).await, ["team_default"]);
        assert_eq!(teams(&stores, &account(5, "monalisa")).await, ["team_default"], "she never signed in");
        // Added while the second account of three had the login: neither the one before it nor the one since.
        for (id, on) in [(20, 0), (21, 1), (22, 0)] {
            assert_eq!(teams(&stores, &account(id, "bob")).await.len(), on, "{id}");
        }
        // Someone acts for the first of these: the one they acted for the day before, not the one they had lost.
        assert_eq!(
            teams(&stores, &account(30, "new")).await,
            ["team_gh_new", "team_gh_old", "team_guest"],
            "a login changed, and a team since"
        );
        assert_eq!(teams(&stores, &account(31, "elsewhere")).await, ["team_gh_moved"], "and none since");
        let shop = ProjectId::parse("prj_shop").unwrap();
        assert!(stores.is_named(&shop, &account(7, "alice")).await.unwrap());
        assert!(!stores.is_named(&shop, &account(9, "alice")).await.unwrap());
        assert!(stores.is_named(&shop, &account(3, "nobody-yet")).await.unwrap(), "the first to come");
        let tokens = stores.tokens(&team("team_default")).await.unwrap();
        assert_eq!(tokens.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["tok_1", "tok_2"]);
    });
}

/// During an upgrade, and after going back a release, the release before still adds members and starts sessions, which
/// say no number for a member: they are on their team by login, until this release signs them in.
#[test]
fn a_member_the_release_before_adds_is_on_their_team_and_known_at_their_next_sign_in() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores.pool,
            &[
                "INSERT INTO members (team, login, added_at) VALUES ('team_a', 'alice', 1) ON CONFLICT DO NOTHING",
                "INSERT INTO sessions (digest, github_id, login, name, orgs, teams, until, github_created_at) VALUES \
                 ('d1', 7, 'alice', NULL, '{}', '{}', 100, NULL)",
            ],
        )
        .await;
        assert_eq!(teams(&stores, &account(7, "alice")).await, ["team_a"]);
        let session = stores.session("d1").await.unwrap().unwrap();
        stores.start_session("d2", session).await.unwrap();
        let members = stores.members(&team("team_a")).await.unwrap();
        assert_eq!(members.iter().map(|m| m.github_id).collect::<Vec<_>>(), [Some(7)]);
        assert_eq!(teams(&stores, &account(9, "alice")).await, [""; 0]);
    });
}

/// A token asked for as its member is being removed is not kept: it waits for the removal, and finds them gone.
#[test]
fn a_token_on_its_way_as_its_member_is_removed_is_not_kept() {
    run(async {
        let (stores, ()) = fresh().await;
        let of = team("team_a");
        sql(&stores.pool, &["INSERT INTO members (team, login, added_at) VALUES ('team_a', 'alice', 1)"])
            .await;
        let mut removing = stores.pool.begin().await.unwrap();
        assert!(crate::members::remove(&mut removing, &of, account(7, "alice").login()).await.unwrap());
        let token = ApiToken {
            id: "tok_1".to_owned(),
            team: of.clone(),
            digest: "t1".to_owned(),
            login: Some(GitHubLogin::parse("alice").unwrap()),
            created_at: Timestamp::from_millis(1),
            expires_at: Timestamp::from_millis(5),
            agent: None,
            client: None,
        };
        let asked = stores.clone();
        let adding = tokio::spawn(async move { asked.add_token(token).await.unwrap() });
        waits_or_ends(&stores, &adding).await;
        removing.commit().await.unwrap();
        assert!(!adding.await.unwrap());
        assert!(stores.tokens(&of).await.unwrap().is_empty());
    });
}

/// Until `task` waits for a lock another transaction holds, or has ended.
async fn waits_or_ends<T>(stores: &PgStores, task: &tokio::task::JoinHandle<T>) {
    let held = "SELECT count(*) FROM pg_stat_activity \
                WHERE datname = current_database() AND wait_event_type = 'Lock'";
    while !task.is_finished() {
        let (waiting,): (i64,) = sqlx::query_as(held).fetch_one(&stores.pool).await.unwrap();
        if waiting > 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
}

/// Two members remove each other: the second waits for the first to be done, and finds they are the last.
#[test]
fn a_member_removed_as_they_remove_the_other_is_the_last_and_stays() {
    run(async {
        let (stores, ()) = fresh().await;
        let of = team("team_a");
        let added =
            "INSERT INTO members (team, login, added_at) VALUES ('team_a', 'alice', 1), ('team_a', 'bob', 1)";
        sql(&stores.pool, &[added]).await;
        let mut first = stores.pool.begin().await.unwrap();
        let alice = GitHubLogin::parse("alice").unwrap();
        assert_eq!(remove_unless_last(&mut first, &of, &alice).await.unwrap(), Removal::Done);
        let (asked, team) = (stores.clone(), of.clone());
        let bob = GitHubLogin::parse("bob").unwrap();
        let second = tokio::spawn(async move { asked.remove_unless_last(&team, &bob).await.unwrap() });
        waits_or_ends(&stores, &second).await;
        first.commit().await.unwrap();
        assert_eq!(second.await.unwrap(), Removal::Last);
        let left = stores.members(&of).await.unwrap();
        assert_eq!(left.iter().map(|m| m.login.as_str()).collect::<Vec<_>>(), ["bob"]);
    });
}

/// However many of one person's requests found a team at once, on connections of their own, they are on one.
#[test]
fn founds_one_team_for_requests_that_race() {
    run(async {
        let (stores, ()) = fresh().await;
        // Every task started before any is awaited, so they race.
        let tasks: Vec<_> = (0..16u64)
            .map(|n| {
                let stores = stores.clone();
                let who = if n % 2 == 0 { account(7, "alice") } else { account(9, "alice") };
                tokio::spawn(async move {
                    let fresh = team(&format!("team_{n}"));
                    let on = stores.found_team(&who, fresh, Timestamp::from_millis(n)).await.unwrap();
                    (who.id(), on.team)
                })
            })
            .collect();
        let mut founded = std::collections::BTreeSet::new();
        for task in tasks {
            founded.insert(task.await.unwrap());
        }
        let ids: Vec<u64> = founded.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [7, 9], "one team for each account: {founded:?}");
        let teams: std::collections::BTreeSet<_> = founded.iter().map(|(_, team)| team).collect();
        assert_eq!(teams.len(), 2, "and never the same one: {founded:?}");
    });
}
