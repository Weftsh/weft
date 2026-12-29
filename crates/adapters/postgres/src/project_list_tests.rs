//! The list read in one go against each table read by itself, with rows beside the rest that this release cannot read.

use std::collections::BTreeMap;

use weft_domain::{Project, ProjectId, RevisionId, TeamId, Timestamp};
use weft_ports::{
    AbuseStore, DeploymentStore, DomainStore, EdgeStore, JobQueue, MoveStore, ProjectStore, ServerStore,
    SpreadStore, StorageStore,
};
use weft_testkit::project_store::project;
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{LIST, ProjectList};
use crate::PgStores;
use crate::deployments::newest_routed;
use crate::tests::{fresh, run};

const NOW: Timestamp = Timestamp::from_millis(50);

/// For each table, rows that read back and one, with `bad` in its name or beside it, that does not. `#` is the team's
/// number. Project `a` is live, with a newer deploy that waits and is built ahead; `b` is nowhere and booked to move.
const ROWS: [&str; 12] = [
    "UPDATE projects SET repo = 'not a repository' WHERE id = 'prj_#bad'",
    "INSERT INTO revisions (id, project, branch, status, created_at, environment, running, github) VALUES \
     ('rev_#live', 'prj_#a', 'main', 'ready', 1, 'production', 'not JSON', NULL), \
     ('rev_#new', 'prj_#a', 'main', 'building', 2, 'production', NULL, NULL), \
     ('rev_#old', 'prj_#b', 'next', 'ready', 1, 'preview', NULL, NULL), \
     ('rev_#next', 'prj_#b', 'next', 'ready', 2, 'preview', NULL, NULL), \
     ('rev_#over', 'prj_#b', 'main', 'failed', 3, 'production', NULL, NULL), \
     ('bad #c', 'prj_#c', 'main', 'ready', 1, 'production', NULL, NULL)",
    "INSERT INTO aliases (project, current, previous, keep, version) VALUES \
     ('prj_#a', 'rev_#live', '{}', 3, 1), ('prj_#b', NULL, '{}', 3, 1), ('prj_#c', 'bad #c', '{}', 3, 1)",
    "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) VALUES \
     ('prj_#a', true, false, 'operator', 'a \"why\"', 3), ('prj_#b', false, true, 'operator', 'put back', 4)",
    "INSERT INTO domains VALUES ('a#.example', 'prj_#a'), ('bad #', 'prj_#a')",
    "INSERT INTO edges (team, cloud, address_id, address, holder, revision, since, routes) VALUES \
     ('team_#', 'hetzner', '4711', '203.0.113.9', 'srv_#a', 1, 1, '{srv_#a}')",
    "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing, memory_mb, address) VALUES \
     ('srv_#a', 'team_#', '0.1.0', 1, 9, 'active', 4096, '203.0.113.1'), \
     ('srv_#b', 'team_#', '0.1.0', 1, 9, 'draining', NULL, NULL), \
     ('srv_#bad', 'team_#', '0.1.0', 1, 9, 'asleep', NULL, NULL)",
    "INSERT INTO placements VALUES ('prj_#a', 'production', 'srv_#b', 512, 1), \
     ('prj_#b', 'preview', 'srv_#a', 256, 1), ('prj_#bad', 'production', 'srv_#a', -1, 1)",
    "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES \
     ('team_#', 'prj_#a', 'srv_#a', 512, 'serving', 1), ('team_#', 'prj_#bad', 'srv_#a', 512, 'resting', 1)",
    "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, \
     changed_at) VALUES \
     ('mov_#over', 'team_#', 'prj_#a', 'production', 'srv_#a', 'srv_#b', 512, 'done', 'drain', 1, 1), \
     ('mov_#now', 'team_#', 'prj_#b', 'preview', 'srv_#a', 'srv_#b', 256, 'booked', 'drain', 3, 3), \
     ('mov_#bad', 'team_#', 'prj_#bad', 'production', 'srv_#a', 'srv_#b', 512, 'booked', 'whim', 3, 3)",
    "INSERT INTO jobs (id, work_key, kind, project, revision, repo, branch, environment, state, holder, lease_until, \
     attempts, max_attempts, renewals, max_renewals, created_at, ahead) VALUES \
     ('job_#new', 'build:rev_#new', 'build', 'prj_#a', 'rev_#new', 'acme/shop', 'main', 'production', 'queued', NULL, \
      NULL, 0, 3, 0, 9, 1, false), \
     ('job_#ahead', 'prebuild:rev_#new', 'build', 'prj_#a', 'rev_#new', 'acme/shop', 'main', 'production', \
      'succeeded', 'srv_#a', NULL, 1, 3, 0, 9, 1, true), \
     ('job_#over', 'build:rev_#over', 'build', 'prj_#b', 'rev_#over', 'acme/docs', 'main', 'production', 'leased', \
      'srv_#a', 60, 1, 3, 0, 9, 2, false), \
     ('job_#again', 'build:rev_#next', 'build', 'prj_#b', 'rev_#next', 'acme/docs', 'next', 'preview', 'leased', \
      'srv_#a', 50, 1, 3, 0, 9, 3, false), \
     ('job_#spent', 'build:rev_#old', 'build', 'prj_#b', 'rev_#old', 'acme/docs', 'next', 'preview', 'leased', \
      'srv_#a', 50, 3, 3, 0, 9, 4, false), \
     ('job_#done', 'build:rev_#live', 'build', 'prj_#a', 'rev_#live', 'acme/shop', 'main', 'production', \
      'succeeded', 'srv_#a', NULL, 1, 3, 0, 9, 1, false), \
     ('job_#bad', 'build:bad #c', 'build', 'prj_#c', 'bad #c', 'not a repository', 'main', 'production', 'queued', \
      NULL, NULL, 0, 3, 0, 9, 5, false)",
    "INSERT INTO storage_connections VALUES ('team_#', 'https://s3.example.com', 'eu', 'bucket-#', '', 'key', 'sealed', 1)",
];

async fn fill(stores: &PgStores, number: &str) {
    for (id, name) in [("a", "shop"), ("b", "docs"), ("c", "blog"), ("bad", "wiki")] {
        let made: Project = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
        ProjectStore::create(stores, made).await.unwrap();
    }
    for rows in ROWS {
        // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
        let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
        assert!(sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0, "{rows}");
    }
}

/// What each table's own read says of `team`, put together as the list is.
async fn one_by_one(stores: &PgStores, team: &TeamId) -> ProjectList {
    let projects = ProjectStore::list(stores, team).await.unwrap();
    let shown: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
    // The rows of the project nobody can read are asked for as well: the list reads them, and nothing shows them.
    let prefix = team.as_str().replace("team_", "prj_");
    let ids = ["a", "b", "c", "bad"].map(|id| ProjectId::parse(&format!("{prefix}{id}")).unwrap());
    let waiting = JobQueue::waiting(stores, &ids, NOW).await.unwrap();
    let leased = JobQueue::leased(stores, &ids, NOW).await.unwrap();
    let builds: Vec<RevisionId> =
        waiting.iter().chain(&leased).map(|job| job.kind.revision().clone()).collect();
    let mut aliases = BTreeMap::new();
    for id in &ids {
        // One that does not read back is refused by itself, and left out of the list.
        if let Some(alias) = stores.alias(id).await.ok().filter(|alias| alias.version() > 0) {
            aliases.insert(id.clone(), alias);
        }
    }
    ProjectList {
        aliases,
        stands: stores.standing(&shown).await.unwrap(),
        projects,
        takedowns: stores.taken_down_of(&ids).await.unwrap(),
        domains: DomainStore::of_projects(stores, &ids).await.unwrap(),
        edge: stores.edge(team).await.unwrap(),
        servers: ServerStore::list(stores, team).await.unwrap(),
        placements: stores.placements_of(&ids).await.unwrap(),
        spreads: stores.spreads_of(&ids).await.unwrap(),
        moving: stores.moving_in(team).await.unwrap(),
        routed: stores.routed(&ids[1..2]).await.unwrap().remove(0).ready,
        prebuilds: stores.prebuilds(&ids, &builds, NOW).await.unwrap(),
        building: stores.building(&ids, &builds.iter().cloned().collect()).await.unwrap(),
        waiting,
        leased,
        bucket: StorageStore::connection(stores, team).await.unwrap().is_some(),
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, ()) = fresh().await;
        for number in ["1", "2"] {
            fill(&stores, number).await;
        }
        let team = TeamId::parse("team_1").unwrap();
        let (list, said) = traced_through(stores.project_list(&team, NOW)).await;
        let list = list.unwrap();
        assert!(!format!("{list:?}").contains("bad"), "{list:?}");
        let ProjectList { projects, stands, takedowns, domains, servers, placements, .. } = &list;
        let sizes = [projects.len(), stands.len(), takedowns.len(), domains.len(), servers.len()];
        assert_eq!((sizes, placements.len()), ([3, 3, 1, 1, 2], 2), "{list:?}");
        let ProjectList { spreads, moving, routed, waiting, leased, prebuilds, building, .. } = &list;
        let sizes = [spreads.len(), moving.len(), routed.len(), waiting.len(), leased.len()];
        assert_eq!((sizes, prebuilds.len(), building.len()), ([1, 1, 1, 2, 1], 1, 1), "{list:?}");
        assert!(list.edge.is_some() && list.bucket && list.aliases.len() == 2, "{list:?}");
        let stood = |stands: &weft_ports::Standing| {
            let id = |revision: &Option<weft_domain::Revision>| revision.as_ref().map(|r| r.id.to_string());
            (id(&stands.newest), id(&stands.production))
        };
        // By name: `blog`, whose one deployment does not read back, `docs` and `shop`.
        let (over, new, live) = ("rev_1over".to_owned(), "rev_1new".to_owned(), "rev_1live".to_owned());
        let expected = [(None, None), (Some(over), None), (Some(new), Some(live))];
        assert_eq!(stands.iter().map(stood).collect::<Vec<_>>(), expected);
        let mut tables: Vec<&str> =
            said.iter().filter_map(|s| s.fields.get("error")?.split('`').nth(1)).collect();
        tables.sort_unstable();
        tables.dedup();
        let read = [
            "aliases",
            "domains",
            "jobs",
            "moves",
            "placements",
            "projects",
            "revisions",
            "servers",
            "spreads",
        ];
        assert_eq!(tables, read, "{said:?}");
        assert_eq!(list, one_by_one(&stores, &team).await);
    });
}

#[test]
fn an_edge_that_does_not_read_back_is_left_out_and_the_rest_is_shown() {
    run(async {
        let (stores, ()) = fresh().await;
        fill(&stores, "1").await;
        let team = TeamId::parse("team_1").unwrap();
        let before = stores.project_list(&team, NOW).await.unwrap();
        sqlx::query("UPDATE edges SET address = 'nowhere'").execute(&stores.pool).await.unwrap();
        let list = stores.project_list(&team, NOW).await.unwrap();
        assert_eq!(list, ProjectList { edge: None, ..before });
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        fill(&stores, "1").await;
        let nobody = TeamId::parse("team_3").unwrap();
        let list = stores.project_list(&nobody, NOW).await.unwrap();
        assert_eq!(list, one_by_one(&stores, &nobody).await);
        assert_eq!((list.projects, list.servers, list.bucket), (Vec::new(), Vec::new(), false));
    });
}

/// Every table is read by the team, or by the ids of what was read by it, and nothing of a secret is asked for.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let mut asked = LIST.to_owned();
    for own in [
        "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))",
        newest_routed!("SELECT project FROM moves WHERE team = $1 AND phase IN ('booked', 'staged')"),
        "projects p CROSS JOIN LATERAL (SELECT * FROM revisions WHERE project = p.id ORDER BY seq DESC LIMIT 1) r \
         WHERE p.team = $1",
        // Of each of the team's servers, what the services on it hold.
        "server = servers.id",
    ] {
        assert!(asked.contains(own), "{own}: {asked}");
        asked = asked.replace(own, "team = $1");
    }
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 19, "{tables:#?}");
    for table in tables {
        assert!(table.contains("team = $1"), "{table}");
    }
    assert!(!LIST.contains("sealed") && !LIST.contains("access_key"), "{LIST}");
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {LIST}"));
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        for index in ["revisions_newest_first", "revisions_routed_by_branch", "jobs_open_by_project"] {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
