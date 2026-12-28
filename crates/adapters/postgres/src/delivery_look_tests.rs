//! What a claim for background jobs looks at read in one go against each table read by itself, for two teams that each
//! named a server the same, with rows beside the rest that this release cannot read.

use std::collections::BTreeMap;

use weft_domain::{EnvTarget, Project, ProjectId, RevisionId, ServerId, TeamId, Timestamp};
use weft_ports::{AbuseStore, BackgroundJobStore, DeploymentStore, ProjectStore, ServerStore};
use weft_testkit::project_store::project;

use super::{DeliveryLook, LOOK};
use crate::PgStores;
use crate::tests::{fresh, run};

/// `#` is the team's number. On `srv_a` are `a`, whose job waits out a backoff, and `b`, one of whose jobs is being
/// delivered. Every other project has a job that came due long before, and none of them is delivered there: `c` has a
/// preview there alone, `d` is on another server, `e` is taken down, and the rows of `f` and `bad` are not to be read, nor is
/// what the production of `g` serves. The team stopped `h`. Nothing is live in production of `i`, nor of `j`, which has a row
/// that says so.
const ROWS: [&str; 6] = [
    "UPDATE projects SET repo = 'not a repository' WHERE id = 'prj_#bad'",
    "UPDATE projects SET stops = 1, stopped_at = 5, stopped_by = 'octocat' WHERE id = 'prj_#h'",
    "INSERT INTO placements VALUES ('prj_#a', 'production', 'srv_a', 512, 1), \
     ('prj_#a', 'preview', 'srv_b', 512, 1), ('prj_#b', 'production', 'srv_a', 512, 1), \
     ('prj_#c', 'preview', 'srv_a', 512, 1), ('prj_#c', 'production', 'srv_b', 512, 1), \
     ('prj_#d', 'production', 'srv_b', 512, 1), ('prj_#e', 'production', 'srv_a', 512, 1), \
     ('prj_#f', 'production', 'srv_a', -1, 1), ('prj_#bad', 'production', 'srv_a', 512, 1), \
     ('prj_#g', 'production', 'srv_a', 512, 1), ('prj_#h', 'production', 'srv_a', 512, 1), \
     ('prj_#i', 'production', 'srv_a', 512, 1), ('prj_#j', 'production', 'srv_a', 512, 1)",
    "INSERT INTO aliases (project, current, previous, keep, version) VALUES \
     ('prj_#a', 'rev_#a', '{}', 5, 1), ('prj_#b', 'rev_#b', '{}', 5, 1), ('prj_#c', 'rev_#c', '{}', 5, 1), \
     ('prj_#d', 'rev_#d', '{}', 5, 1), ('prj_#e', 'rev_#e', '{}', 5, 1), ('prj_#f', 'rev_#f', '{}', 5, 1), \
     ('prj_#bad', 'rev_#bad', '{}', 5, 1), ('prj_#g', 'no id', '{}', 5, 1), \
     ('prj_#h', 'rev_#h', '{}', 5, 1), ('prj_#j', NULL, '{}', 5, 1)",
    "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) VALUES \
     ('prj_#e', true, false, 'operator', 'a \"why\"', 3), ('prj_#b', false, true, 'operator', 'put back', 4)",
    "INSERT INTO background_jobs (id, team, project, path, payload, created_at, state, due, holder, lease_until, \
     settled_at, attempts, max_attempts) VALUES \
     ('bjob_#a', 'team_#', 'prj_#a', '/', '', 1, 'waiting', 7#0, NULL, NULL, NULL, 1, 5), \
     ('bjob_#b1', 'team_#', 'prj_#b', '/', '', 1, 'delivering', NULL, 'srv_a', 8#0, NULL, 1, 5), \
     ('bjob_#b2', 'team_#', 'prj_#b', '/', '', 1, 'done', NULL, NULL, NULL, 2, 1, 5), \
     ('bjob_#b3', 'team_#', 'prj_#b', '/', '', 1, 'dead', NULL, NULL, NULL, 2, 5, 5), \
     ('bjob_#c', 'team_#', 'prj_#c', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#d', 'team_#', 'prj_#d', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#e', 'team_#', 'prj_#e', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#f', 'team_#', 'prj_#f', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#bad', 'team_#', 'prj_#bad', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#g', 'team_#', 'prj_#g', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#h', 'team_#', 'prj_#h', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#i', 'team_#', 'prj_#i', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5), \
     ('bjob_#j', 'team_#', 'prj_#j', '/', '', 1, 'waiting', 1, NULL, NULL, NULL, 0, 5)",
];

const NAMES: [(&str, &str); 11] = [
    ("a", "shop"),
    ("b", "docs"),
    ("c", "blog"),
    ("d", "wiki"),
    ("e", "phish"),
    ("f", "low"),
    ("bad", "odd"),
    ("g", "later"),
    ("h", "halted"),
    ("i", "never"),
    ("j", "none"),
];

fn here() -> ServerId {
    ServerId::parse("srv_a").unwrap()
}

async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for (id, name) in NAMES {
            let made = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
            ProjectStore::create(&stores, made).await.unwrap();
        }
        for rows in ROWS {
            // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
            let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
            assert!(
                sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0,
                "{rows}"
            );
        }
    }
    stores
}

/// What each table's own read says, put together as the look is.
async fn one_by_one(stores: &PgStores, team: &TeamId) -> DeliveryLook {
    let mut projects = ProjectStore::list(stores, team).await.unwrap();
    let ids = |projects: &[Project]| -> Vec<ProjectId> { projects.iter().map(|p| p.id.clone()).collect() };
    let down = stores.taken_down_of(&ids(&projects)).await.unwrap();
    let placed = stores.placements_of(&ids(&projects)).await.unwrap();
    projects.retain(|project| {
        let on = |at: &weft_domain::Placement| {
            at.project == project.id && at.server == here() && at.environment == EnvTarget::Production
        };
        let halted = project.stopped.is_some() || down.iter().any(|takedown| takedown.project == project.id);
        placed.iter().any(on) && !halted
    });
    let mut serves = BTreeMap::new();
    let mut read = Vec::new();
    for project in projects {
        let Ok(alias) = stores.alias(&project.id).await else { continue };
        let Some(revision) = alias.current() else { continue };
        serves.insert(project.id.clone(), revision.clone());
        read.push(project);
    }
    DeliveryLook { next: stores.next_due(&ids(&read)).await.unwrap(), projects: read, serves }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone() {
    run(async {
        let stores = two_teams().await;
        for (number, next) in [("1", 710), ("2", 720)] {
            let team = TeamId::parse(&format!("team_{number}")).unwrap();
            let look = stores.delivery_look(&team, &here()).await.unwrap();
            let ids: Vec<&str> = look.projects.iter().map(|project| project.id.as_str()).collect();
            assert_eq!(ids, [format!("prj_{number}b"), format!("prj_{number}a")], "by name");
            let serves = ["a", "b"].map(|of| (format!("prj_{number}{of}"), format!("rev_{number}{of}")));
            let serves = serves.map(|(p, r)| (ProjectId::parse(&p).unwrap(), RevisionId::parse(&r).unwrap()));
            assert_eq!(look.serves, BTreeMap::from(serves));
            assert_eq!(look.next, Some(Timestamp::from_millis(next)), "a job that waits out its backoff");
            assert_eq!(look, one_by_one(&stores, &team).await);
        }
        let none = TeamId::parse("team_3").unwrap();
        assert_eq!(stores.delivery_look(&none, &here()).await.unwrap(), DeliveryLook::default());
    });
}

#[test]
fn is_due_from_the_moment_the_next_is() {
    let at = Timestamp::from_millis;
    let look = DeliveryLook { next: Some(at(50)), ..DeliveryLook::default() };
    assert_eq!([49, 50, 51].map(|now| look.due(at(now))), [false, true, true]);
    assert!(!DeliveryLook::default().due(at(50)), "no job is open");
}

/// Every table is read by the team, or by the team's projects that are placed on the server.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))";
    let asked = LOOK.replace(own, "team = $1");
    let placed = "ANY (ARRAY(SELECT project FROM placements WHERE team = $1 AND server = $2 \
                  AND environment = 'production'))";
    let asked = asked.replace(placed, "the team's: team = $1");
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
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {LOOK}"));
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").bind("srv_a").fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        assert!(plan.iter().any(|line| line.contains("background_jobs_open")), "{plan:#?}");
    });
}
