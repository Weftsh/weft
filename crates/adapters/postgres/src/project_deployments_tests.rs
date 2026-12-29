//! One project's deployments read in one go against each table read by itself, with rows beside the rest that this
//! release cannot read, and another team's project of the same name.

use weft_domain::{OverMemory, ProjectId, ProjectSlug, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeletedBranches, DeploymentStore, DiskWriteStore, ProjectStore};
use weft_testkit::project_store::project;
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{PAGE, ProjectDeployments};
use crate::PgStores;
use crate::tests::{fresh, run};

const SINCE: Timestamp = Timestamp::from_millis(5);

/// For each table, rows that count, one that does not read back and, where that can be, one said too long ago. `#` is the
/// team's number. `a` is its project `shop`, and `b` another of its projects.
const ROWS: [&str; 6] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment) VALUES \
     ('rev_#old', 'prj_#a', 'main', 'ready', 1, 'production'), \
     ('bad #', 'prj_#a', 'main', 'ready', 2, 'production'), \
     ('rev_#new', 'prj_#a', 'main', 'ready', 3, 'production'), \
     ('rev_#other', 'prj_#b', 'main', 'ready', 4, 'production')",
    "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) VALUES \
     ('prj_#a', 'rev_#old', '{}', 3, 4, true, '{rev_#new}'), ('prj_#b', 'rev_#other', '{}', 3, 1, false, '{}')",
    "INSERT INTO disk_writes (project, revision, server, writes, at) VALUES \
     ('prj_#a', 'rev_#old', 'srv_#a', '{\"files\": 1, \"bytes\": 10, \"places\": [\"data/\"]}', 5), \
     ('prj_#a', 'rev_#old', 'srv_#b', '{\"files\": 2, \"bytes\": 20, \"places\": [\"tmp/\"]}', 9), \
     ('prj_#a', 'rev_#new', 'srv_#a', 'not JSON', 9), \
     ('prj_#a', 'rev_#new', 'srv_#b', '{\"files\": 4, \"bytes\": 40}', 4), \
     ('prj_#b', 'rev_#other', 'srv_#a', '{\"files\": 8, \"bytes\": 80}', 9)",
    "INSERT INTO preview_removals (project, branch, newest, due_at) VALUES \
     ('prj_#a', 'login', 'rev_#old', 7), ('prj_#a', 'cart', 'bad #', 8), ('prj_#b', 'login', 'rev_#other', 9)",
    "INSERT INTO app_state_words (server, team, at, tls) VALUES \
     ('srv_#a', 'team_#', 5, 'not JSON'), ('srv_#b', 'team_#', 4, '{}'), ('srv_#c', 'team_#', 9, '{}')",
    "INSERT INTO app_states (server, project, revision, awake, stands_in_for, stands_in_failed, over_memory_last, \
     over_memory_limit_mb, over_memory_times) VALUES \
     ('srv_#a', 'prj_#a', 'rev_#new', 'running', 'rev_#old', 'no \"room\"', 4, 128, 3), \
     ('srv_#a', 'prj_#a', 'rev_#old', 'dreaming', NULL, NULL, NULL, NULL, NULL), \
     ('srv_#a', 'prj_#b', 'rev_#other', 'frozen', NULL, NULL, NULL, NULL, NULL), \
     ('srv_#b', 'prj_#a', 'rev_#old', 'frozen', NULL, NULL, NULL, NULL, NULL)",
];

fn shop() -> ProjectSlug {
    ProjectSlug::parse("shop").unwrap()
}

fn team(number: &str) -> TeamId {
    TeamId::parse(&format!("team_{number}")).unwrap()
}

/// Teams 1 and 2, each with a `shop`.
async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for (id, name) in [("a", "shop"), ("b", "docs")] {
            let made = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
            ProjectStore::create(&stores, made).await.unwrap();
        }
        for rows in ROWS {
            // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
            let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
            sqlx::query(statement).execute(&stores.pool).await.unwrap();
        }
    }
    stores
}

#[test]
fn reads_what_each_table_s_own_read_does_for_the_one_project_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let stores = two_teams().await;
        for number in ["1", "2"] {
            let team = team(number);
            let (page, said) = traced_through(stores.project_deployments(&team, &shop(), SINCE, SINCE)).await;
            let page = page.unwrap();
            let id = ProjectId::parse(&format!("prj_{number}a")).unwrap();
            let one_by_one = ProjectDeployments {
                revisions: stores.revisions(&id).await.unwrap(),
                alias: stores.alias(&id).await.unwrap(),
                writes: DiskWriteStore::read(&stores, &id, SINCE.as_millis()).await.unwrap(),
                waiting: stores.waiting_removals(&id).await.unwrap(),
                words: AppStateStore::read(&stores, &team, SINCE).await.unwrap(),
            };
            assert_eq!(page, one_by_one);
            let ids: Vec<&str> = page.revisions.iter().map(|r| r.id.as_str()).collect();
            let (new, old) = (format!("rev_{number}new"), format!("rev_{number}old"));
            assert_eq!(ids, [new.as_str(), old.as_str()]);
            assert_eq!(page.alias.current().map(|id| id.as_str()), Some(old.as_str()));
            assert!(page.alias.rolled_back());
            let wrote: Vec<_> = page.writes.iter().map(|(id, writes)| (id.as_str(), writes.files)).collect();
            assert_eq!(wrote, [(old.as_str(), 3)]);
            let waits: Vec<_> = page.waiting.iter().map(|(of, r)| (of.as_str(), r.newest.as_str())).collect();
            assert_eq!(waits, [("login", old.as_str())]);
            assert_eq!(page.words.iter().map(|word| word.apps.len()).collect::<Vec<_>>(), [2, 0]);
            let over: Vec<_> =
                page.words.iter().flat_map(|word| &word.apps).filter_map(|app| app.over_memory).collect();
            assert_eq!(over, [OverMemory { last: Timestamp::from_millis(4), limit_mb: 128, times: 3 }]);
            for table in ["revisions", "app_states", "preview_removals"] {
                let of_it = |error: &String| error.contains(&format!("`{table}`"));
                assert!(said.iter().any(|s| s.fields.get("error").is_some_and(of_it)), "{table}: {said:?}");
            }
        }
    });
}

#[test]
fn a_name_the_team_has_no_project_of_has_no_deployments_whoever_else_has_one() {
    run(async {
        let stores = two_teams().await;
        let theirs = project("prj_3a", "team_3", "theirs");
        ProjectStore::create(&stores, theirs).await.unwrap();
        for (number, name) in [("1", "theirs"), ("1", "nothing"), ("3", "shop")] {
            let name = ProjectSlug::parse(name).unwrap();
            let page = stores.project_deployments(&team(number), &name, SINCE, SINCE).await.unwrap();
            assert_eq!(page, ProjectDeployments { words: page.words.clone(), ..Default::default() });
        }
    });
}

/// Without what production points at, no deployment would be shown as live.
#[test]
fn an_alias_that_does_not_read_back_fails_the_whole_as_it_does_by_itself() {
    run(async {
        let stores = two_teams().await;
        sqlx::query("UPDATE aliases SET current = 'bad id'").execute(&stores.pool).await.unwrap();
        let read = stores.project_deployments(&team("1"), &shop(), SINCE, SINCE).await;
        let alone = stores.alias(&ProjectId::parse("prj_1a").unwrap()).await;
        assert_eq!(read.unwrap_err().to_string(), alone.unwrap_err().to_string());
    });
}

/// Every table is read by the team, or by the one project of the team's that has the name.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = (SELECT id FROM projects WHERE team = $1 AND name = $3)";
    let asked = PAGE.replace(own, "team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 5, "{tables:#?}");
    for table in tables {
        assert!(table.contains("team = $1"), "{table}");
    }
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {PAGE}"));
        let plan: Vec<String> = sqlx::query_scalar(explained)
            .bind("team_1")
            .bind(1_i64)
            .bind("shop")
            .bind(1_i64)
            .fetch_all(&mut *asked)
            .await
            .unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
    });
}
