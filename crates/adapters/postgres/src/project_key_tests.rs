//! How production's key stands read in one go against each table read by itself, beside another team's project of the same
//! name, and refused whole where a row of it does not read.

use weft_domain::{ProjectId, ProjectSlug, TeamId};
use weft_ports::{AppKeyStore, DeploymentStore, ProjectStore};
use weft_testkit::project_store::project;

use super::{PAGE, ProjectKey};
use crate::PgStores;
use crate::tests::{fresh, run};

/// `#` is the team's number. `a` is its project `shop`, `b` its `docs`, which serves a preview nothing is recorded of, `c`
/// its `blog`, which serves what is gone, and `d` its `wiki`, which has nothing.
const ROWS: [&str; 4] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment) VALUES \
     ('rev_#old', 'prj_#a', 'main', 'ready', 1, 'production'), \
     ('rev_#new', 'prj_#a', 'main', 'ready', 2, 'production'), \
     ('rev_#login', 'prj_#b', 'login', 'ready', 3, 'preview')",
    "INSERT INTO aliases (project, current, previous, keep, version, rolled_back, passed_over) VALUES \
     ('prj_#a', 'rev_#old', '{}', 3, 4, true, '{}'), ('prj_#b', 'rev_#login', '{}', 3, 1, false, '{}'), \
     ('prj_#c', 'rev_#gone', '{}', 3, 1, false, '{}')",
    "INSERT INTO app_key_rotations (project, generation, rotated_by, rotated_at) VALUES \
     ('prj_#a', 2, 'octo\"cat', 7), ('prj_#b', 1, 'person-#', 8)",
    "INSERT INTO app_key_given (project, revision, generation) VALUES \
     ('prj_#a', 'rev_#old', 1), ('prj_#a', 'rev_#new', 2), ('prj_#c', 'rev_#gone', 0)",
];

const NAMES: [(&str, &str); 4] = [("a", "shop"), ("b", "docs"), ("c", "blog"), ("d", "wiki")];

fn slug(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

fn team(number: &str) -> TeamId {
    TeamId::parse(&format!("team_{number}")).unwrap()
}

/// Teams 1 and 2, with projects of the same names.
async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for (id, name) in NAMES {
            let made = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
            ProjectStore::create(&stores, made).await.unwrap();
        }
        for rows in ROWS {
            write(&stores, &rows.replace('#', number)).await;
        }
    }
    stores
}

async fn write(stores: &PgStores, statement: &str) {
    // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
    let statement = sqlx::AssertSqlSafe(statement.to_owned());
    assert!(sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0);
}

/// What each table's own read says of `project`.
async fn one_by_one(stores: &PgStores, project: &ProjectId) -> ProjectKey {
    let production = stores.production(project).await.unwrap();
    let Some(id) = stores.alias(project).await.unwrap().current().cloned() else {
        return ProjectKey { production, ..ProjectKey::default() };
    };
    let revision = stores.revision(project, &id).await.unwrap();
    let given = stores.given(project, &id).await.unwrap();
    ProjectKey { production, serves: Some(id), revision, given }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_the_one_project() {
    run(async {
        let stores = two_teams().await;
        for number in ["1", "2"] {
            for ((id, name), (rotations, serves, there, given)) in NAMES.into_iter().zip([
                (2, Some("old"), true, Some(1)),
                (1, Some("login"), true, None),
                (0, Some("gone"), false, Some(0)),
                (0, None, false, None),
            ]) {
                let key = stores.project_key(&team(number), &slug(name)).await.unwrap().unwrap();
                let id = ProjectId::parse(&format!("prj_{number}{id}")).unwrap();
                assert_eq!(key, one_by_one(&stores, &id).await, "{name}");
                assert_eq!((key.production.generation, key.given), (rotations, given), "{name}");
                assert_eq!(key.revision.is_some(), there, "{name}");
                let serves = serves.map(|id| format!("rev_{number}{id}"));
                assert_eq!(key.serves.map(|id| id.to_string()), serves, "{name}");
            }
        }
    });
}

#[test]
fn a_name_the_team_has_no_project_of_has_no_key_whoever_else_has_one() {
    run(async {
        let stores = two_teams().await;
        ProjectStore::create(&stores, project("prj_3a", "team_3", "theirs")).await.unwrap();
        for (number, name) in [("1", "theirs"), ("1", "nothing"), ("3", "shop")] {
            assert_eq!(stores.project_key(&team(number), &slug(name)).await.unwrap(), None, "{name}");
        }
    });
}

/// Left out, any of these would have the answer say of the key what is not so.
#[test]
fn a_row_that_does_not_read_is_an_error_and_not_a_key_never_rotated() {
    for (table, broken) in [
        ("app_key_rotations", "UPDATE app_key_rotations SET generation = -1 WHERE project = 'prj_1a'"),
        ("app_key_given", "UPDATE app_key_given SET generation = -1 WHERE revision = 'rev_1old'"),
        ("aliases", "UPDATE aliases SET current = 'not an id' WHERE project = 'prj_1a'"),
        ("revisions", "UPDATE revisions SET promoted_from = 'not an id' WHERE id = 'rev_1old'"),
    ] {
        run(async {
            let stores = two_teams().await;
            write(&stores, broken).await;
            let refused = stores.project_key(&team("1"), &slug("shop")).await.unwrap_err().to_string();
            assert!(refused.contains(&format!("`{table}`")), "{table}: {refused}");
            assert!(stores.project_key(&team("2"), &slug("shop")).await.unwrap().is_some(), "{table}");
        });
    }
}

#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = (SELECT id FROM projects WHERE team = $1 AND name = $2)";
    let asked = PAGE.replace(own, "team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 7, "{tables:#?}");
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
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").bind("shop").fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
    });
}
