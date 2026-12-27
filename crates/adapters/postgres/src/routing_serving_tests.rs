//! What a team's apps serve, read in one go, against each table read by itself, with rows beside the rest that this
//! release cannot read.

use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeploymentStore, PublishedNameStore};
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{RoutingServing, SERVING};
use crate::PgStores;
use crate::server_list::tests::fill;
use crate::tests::{fresh, run};

/// A word said before this time is read no longer.
const SINCE: Timestamp = Timestamp::from_millis(5);

/// `a` has a branch built twice, one whose newest build was removed, one built and failed, and one with a build that does
/// not read back; it serves a promoted preview. `b` serves a build whose row does not read back. `bad`, a project whose
/// own row does not read back, has a build and serves it. `#` is the team's number.
const ROWS: [&str; 3] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment, promoted_from, removed_at, removed_by) \
     VALUES ('rev_#old', 'prj_#a', 'fix', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#idea', 'prj_#a', 'idea', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#fix', 'prj_#a', 'fix', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#gone', 'prj_#a', 'idea', 'ready', 1, 'preview', NULL, 2, 'octocat'), \
     ('rev_#failed', 'prj_#a', 'fix', 'failed', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#promoted', 'prj_#a', 'idea', 'ready', 1, 'production', 'rev_#idea', NULL, NULL), \
     ('rev_#main', 'prj_#b', 'main', 'ready', 1, 'production', NULL, NULL, NULL), \
     ('rev_#unread', 'prj_#b', 'odd', 'ready', 1, 'production', 'bad #', NULL, NULL), \
     ('bad #', 'prj_#b', 'odd', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#wiki', 'prj_#bad', 'main', 'ready', 1, 'production', NULL, NULL, NULL)",
    "INSERT INTO aliases (project, current, previous, keep, version) VALUES \
     ('prj_#a', 'rev_#promoted', '{}', 3, 1), ('prj_#b', 'rev_#unread', '{}', 3, 1), \
     ('prj_#bad', 'bad #', '{}', 3, 1)",
    "INSERT INTO published_names (name, team, addresses) VALUES ('shop-#.weft.app', 'team_#', '{95.217.0.1}'), \
     ('Docs-#.weft.app', 'team_#', '{95.217.0.1,2001:db8::1}'), ('bad-#.weft.app', 'team_#', '{nowhere}')",
];

async fn two_teams() -> (PgStores, TeamId) {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        fill(&stores, number).await;
        for rows in ROWS {
            // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
            let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
            assert!(
                sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0,
                "{rows}"
            );
        }
    }
    (stores, TeamId::parse("team_1").unwrap())
}

fn ids<const N: usize>(projects: [&str; N]) -> [ProjectId; N] {
    projects.map(|id| ProjectId::parse(id).unwrap())
}

/// What each table's own read says of `team`, put together as the one statement does.
async fn one_by_one(stores: &PgStores, team: &TeamId, projects: &[ProjectId]) -> RoutingServing {
    RoutingServing {
        routed: stores.routed(projects).await.unwrap(),
        names: stores.published_names_of(team).await.unwrap(),
        words: AppStateStore::read(stores, team, SINCE).await.unwrap(),
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, team) = two_teams().await;
        let asked = ids(["prj_1b", "prj_1a"]);
        let (serving, said) = traced_through(stores.routing_serving(&team, &asked, SINCE)).await;
        let serving = serving.unwrap();
        let shown = format!("{serving:?}");
        // Every id and name of the other team has its number. `wiki` was not asked about.
        for no in ["bad", "wiki", "team_2", "prj_2", "srv_2", "RevisionId(\"rev_2", "-2.weft.app"] {
            assert!(!shown.contains(no), "{no}: {shown}");
        }
        let routed: Vec<_> = serving
            .routed
            .iter()
            .map(|of| {
                let ready: Vec<_> = of.ready.iter().map(|build| build.id.as_str()).collect();
                (of.project.as_str(), of.production.as_ref().map(|id| id.as_str()), ready)
            })
            .collect();
        // A production whose build does not read back is served all the same.
        let expected = [
            ("prj_1b", Some("rev_1unread"), vec!["rev_1main"]),
            ("prj_1a", Some("rev_1promoted"), vec!["rev_1fix", "rev_1idea"]),
        ];
        assert_eq!(routed, expected, "as asked, each one's newest first");
        let names: Vec<_> = serving.names.iter().map(|n| (n.name.as_str(), n.addresses.len())).collect();
        assert_eq!(names, [("Docs-1.weft.app", 2), ("shop-1.weft.app", 1)]);
        let words: Vec<_> = serving.words.iter().map(|w| (w.server.as_str(), w.apps.len())).collect();
        assert_eq!(words, [("srv_1a", 2), ("srv_1b", 0)], "no word as old as srv_1old's");
        let mut tables: Vec<&str> =
            said.iter().filter_map(|s| s.fields.get("error")?.split('`').nth(1)).collect();
        tables.sort_unstable();
        tables.dedup();
        let read = ["aliases", "app_state_words", "app_states", "published_names", "revisions"];
        assert_eq!(tables, read, "{said:?}");
        assert_eq!(serving, one_by_one(&stores, &team, &asked).await);
    });
}

/// A team's words may be thousands of rows, and only where an app spreads does its table say what runs where.
#[test]
fn a_team_with_no_spread_gets_no_word_back() {
    run(async {
        let (stores, team) = two_teams().await;
        sqlx::query("DELETE FROM spreads WHERE team = 'team_1'").execute(&stores.pool).await.unwrap();
        let said = AppStateStore::read(&stores, &team, SINCE).await.unwrap();
        assert_eq!(said.len(), 2, "its servers have said something");
        let words: Option<String> = sqlx::query_as::<_, super::Gathered>(SERVING)
            .bind("team_1")
            .bind(5_i64)
            .fetch_one(&stores.pool)
            .await
            .unwrap()
            .2;
        assert_eq!(words, None, "none leaves the database");
        let serving = stores.routing_serving(&team, &ids(["prj_1a"]), SINCE).await.unwrap();
        assert_eq!((serving.words.len(), serving.routed[0].ready.len()), (0, 2));
        let theirs = stores.routing_serving(&TeamId::parse("team_2").unwrap(), &[], SINCE).await.unwrap();
        assert_eq!(theirs.words.len(), 2, "the other team has its spread");
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, _) = two_teams().await;
        let nobody = TeamId::parse("team_3").unwrap();
        let serving = stores.routing_serving(&nobody, &[], SINCE).await.unwrap();
        assert_eq!((serving.routed, serving.names, serving.words), (Vec::new(), Vec::new(), Vec::new()));
        // Asked about another team's project, it has none of its builds: the statement asks by team.
        let theirs = stores.routing_serving(&nobody, &ids(["prj_1a"]), SINCE).await.unwrap();
        assert_eq!((theirs.routed[0].production.as_ref(), theirs.routed[0].ready.len()), (None, 0));
    });
}

/// Every table is read by the team, or by the ids of what was read by it.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))";
    let joined = "app_state_words w LEFT JOIN app_states s ON s.server = w.server WHERE w.team = $1";
    let asked = SERVING.replace(own, "team = $1").replace(joined, "words WHERE team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 5, "{tables:#?}");
    for table in tables {
        assert!(table.contains(" WHERE team = $1"), "{table}");
    }
    assert!(!SERVING.contains(';') && SERVING.starts_with("SELECT "), "one statement: {SERVING}");
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {SERVING}"));
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").bind(5_i64).fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        let read =
            ["revisions_routed_by_branch", "aliases_pkey", "app_state_words_team", "published_names_pkey"];
        for index in read {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
