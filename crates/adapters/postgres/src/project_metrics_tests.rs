//! One project's metrics read in one go against each table read by itself, with rows beside the rest that this release
//! cannot read, and another team's project of the same name.

use weft_domain::{ProjectId, ProjectSlug, RevisionId, TeamId};
use weft_ports::{DeploymentStore, MetricStore, ProjectStore};
use weft_testkit::project_store::project;

use super::{PAGE, ProjectMetrics};
use crate::PgStores;
use crate::deployments::newest_routed;
use crate::gathered::id_of_the_project;
use crate::tests::{fresh, run};

/// `#` is the team's number. `a` is its project `shop`, and `b` another of its projects.
const ROWS: [&str; 3] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment) VALUES \
     ('rev_#old', 'prj_#a', 'main', 'ready', 1, 'production'), \
     ('rev_#new', 'prj_#a', 'main', 'ready', 2, 'production'), \
     ('rev_#login', 'prj_#a', 'login', 'ready', 3, 'preview'), \
     ('bad #', 'prj_#a', 'cart', 'ready', 4, 'preview'), \
     ('rev_#failed', 'prj_#a', 'docs', 'failed', 5, 'preview'), \
     ('rev_#other', 'prj_#b', 'main', 'ready', 6, 'production')",
    "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) VALUES \
     ('prj_#a', 'rev_#old', '{}', 3, 4, true, '{}'), ('prj_#b', 'rev_#other', '{}', 3, 1, false, '{}')",
    "INSERT INTO metric_minutes (project, revision, server, minute, requests, ok, redirects, client_errors, \
     server_errors, p50_us, p95_us, bytes_out, cpu_ms, memory_mb, fullest_used_mb, fullest_limit_mb) VALUES \
     ('prj_#a', 'rev_#old', 'srv_b', 60000, 1, 2, 3, 4, 5, 6, 7, 9007199254740993, 9, 10, 11, 12), \
     ('prj_#a', 'rev_#old', 'srv_a', 60000, 2, 2, 0, 0, 0, 0, 0, 0, NULL, NULL, NULL, NULL), \
     ('prj_#a', 'rev_#login', 'srv_a', 60000, 3, 3, 0, 0, 0, 0, 0, 0, NULL, 5, NULL, NULL), \
     ('prj_#a', 'rev_#login', 'srv_a', 120000, 4, 4, 0, 0, 0, 0, 0, 0, NULL, 5, NULL, NULL), \
     ('prj_#a', 'rev_#old', 'srv_a', 0, 5, 5, 0, 0, 0, 0, 0, 0, NULL, NULL, NULL, NULL), \
     ('prj_#b', 'rev_#other', 'srv_a', 60000, 6, 6, 0, 0, 0, 0, 0, 0, NULL, NULL, NULL, NULL)",
];

const SINCE: u64 = 60_000;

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
fn reads_what_each_table_s_own_read_does_for_the_one_project_and_of_one_deployment_its_own_minutes() {
    run(async {
        let stores = two_teams().await;
        for (number, others) in [("1", "2"), ("2", "1")] {
            let id = ProjectId::parse(&format!("prj_{number}a")).unwrap();
            let routed = stores.routed(std::slice::from_ref(&id)).await.unwrap().pop().unwrap();
            assert_eq!(routed.production.as_ref().unwrap().as_str(), format!("rev_{number}old"));
            let ready: Vec<&str> = routed.ready.iter().map(|r| r.id.as_str()).collect();
            assert_eq!(ready, [format!("rev_{number}login"), format!("rev_{number}new")]);
            for (asked, known, minutes) in [
                (None, false, 4),
                (Some(format!("rev_{number}login")), true, 2),
                (Some(format!("rev_{number}failed")), true, 0),
                (Some(format!("rev_{number}other")), false, 0),
                (Some(format!("rev_{others}old")), false, 0),
            ] {
                let asked = asked.map(|id| RevisionId::parse(&id).unwrap());
                let page =
                    stores.project_metrics(&team(number), &shop(), asked.as_ref(), SINCE).await.unwrap();
                let one_by_one = ProjectMetrics {
                    rows: MetricStore::read(&stores, &id, asked.as_ref().map(RevisionId::as_str), SINCE)
                        .await
                        .unwrap(),
                    known,
                    production: routed.production.clone(),
                    ready: routed.ready.clone(),
                };
                assert_eq!(one_by_one.rows.len(), minutes, "{asked:?}");
                assert_eq!(page.unwrap(), one_by_one, "{asked:?}");
            }
        }
    });
}

#[test]
fn a_name_the_team_has_no_project_of_has_no_metrics_whoever_else_has_one() {
    run(async {
        let stores = two_teams().await;
        ProjectStore::create(&stores, project("prj_3a", "team_3", "theirs")).await.unwrap();
        for (number, name) in [("1", "theirs"), ("1", "nothing"), ("3", "shop")] {
            let name = ProjectSlug::parse(name).unwrap();
            assert_eq!(stores.project_metrics(&team(number), &name, None, 0).await.unwrap(), None);
        }
        let theirs = ProjectSlug::parse("theirs").unwrap();
        let empty = stores.project_metrics(&team("3"), &theirs, None, 0).await.unwrap();
        assert_eq!(empty, Some(ProjectMetrics::default()), "a project with nothing yet is found");
    });
}

/// Every table is read by the team, or by the one project of the team's that has the name.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = (SELECT id FROM projects WHERE team = $1 AND name = $3)";
    let newest = newest_routed!(id_of_the_project!("$3"));
    assert!(PAGE.contains(newest), "{PAGE}");
    let asked = PAGE.replace(newest, "revisions WHERE team = $1").replace(own, "team = $1");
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
            .bind(Some("rev_1"))
            .fetch_all(&mut *asked)
            .await
            .unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
    });
}
