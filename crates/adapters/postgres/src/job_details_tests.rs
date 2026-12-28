//! What a build is told of read in one go against each table read by itself, for each of two teams with the same rows, some
//! of which this release cannot read.

use weft_domain::{ProjectId, RevisionId, TeamId};
use weft_ports::{
    DeploymentStore, DomainStore, FigureStore, MoveStore, ProjectStore, ServerStore, SpreadStore, UploadStore,
};
use weft_testkit::project_store::project;

use super::{DETAILS, JobDetails};
use crate::PgStores;
use crate::deployments::newest_routed;
use crate::gathered::ids_of_the_team;
use crate::tests::{fresh, run};

/// For each table, rows of the build's project `a` and of `b`, another of the team's, and one that does not read back.
/// `#` is the team's number.
const ROWS: [&str; 7] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment, running, github) VALUES \
     ('rev_#live', 'prj_#a', 'main', 'ready', 1, 'production', '{\"site\": {\"kind\": \"static\"}}', NULL), \
     ('bad #', 'prj_#a', 'main', 'ready', 2, 'production', NULL, NULL), \
     ('rev_#new', 'prj_#a', 'main', 'building', 3, 'production', NULL, '{\"repo\": 7}'), \
     ('rev_#idea', 'prj_#b', 'idea', 'ready', 4, 'preview', NULL, NULL)",
    "INSERT INTO aliases (project, current, previous, keep, version) VALUES \
     ('prj_#a', 'rev_#live', '{}', 3, 1), ('prj_#b', 'bad #', '{}', 3, 1)",
    "INSERT INTO placements (project, environment, server, memory_mb, placed_at, say_deploy, say_made_at, \
     say_memory_mb, say_own) VALUES ('prj_#a', 'production', 'srv_#a', 512, 1, 'rev_#new', 3, 300, true), \
     ('prj_#a', 'preview', 'srv_#a', -1, 1, NULL, NULL, NULL, false), \
     ('prj_#b', 'preview', 'srv_#a', 256, 1, 'rev_#idea', 4, 256, true)",
    "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES \
     ('team_#', 'prj_#a', 'srv_#b', 512, 'serving', 1), ('team_#', 'prj_#a', 'srv_#c', 512, 'resting', 1), \
     ('team_#', 'prj_#b', 'srv_#b', 512, 'serving', 1)",
    "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, \
     changed_at) VALUES \
     ('mov_#over', 'team_#', 'prj_#a', 'production', 'srv_#c', 'srv_#a', 512, 'done', 'drain', 1, 1), \
     ('mov_#now', 'team_#', 'prj_#a', 'production', 'srv_#a', 'srv_#c', 512, 'booked', 'drain', 3, 3), \
     ('mov_#bad', 'team_#', 'prj_#b', 'preview', 'srv_#a', 'srv_#c', 256, 'booked', 'whim', 3, 3)",
    "INSERT INTO domains VALUES ('a#.example', 'prj_#a'), ('b#.example', 'prj_#b'), ('bad #', 'prj_#a')",
    "INSERT INTO uploads (id, team, project, bytes, sha256, place, arrived, deployed, created_at, archive) VALUES \
     ('upl_#a', 'team_#', 'prj_#a', 4, 'abcd', 'control-plane', true, 'rev_#new', 1, 'kept'), \
     ('upl_#b', 'team_#', 'prj_#a', 4, 'abcd', 'bucket', false, NULL, 1, NULL)",
];

fn team(number: &str) -> TeamId {
    TeamId::parse(&format!("team_{number}")).unwrap()
}

fn id(number: &str, name: &str) -> ProjectId {
    ProjectId::parse(&format!("prj_{number}{name}")).unwrap()
}

fn rev(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for (its, name) in [("a", "shop"), ("b", "docs")] {
            let made = project(id(number, its).as_str(), team(number).as_str(), name);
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
fn reads_what_each_table_s_own_read_does_for_one_team_alone() {
    run(async {
        let stores = two_teams().await;
        for number in ["1", "2"] {
            let (shop, ids) = (id(number, "a"), [id(number, "b"), id(number, "a")]);
            let new = rev(&format!("rev_{number}new"));
            let details = stores.job_details(&team(number), (&shop, &new), &ids).await.unwrap();
            let of = std::slice::from_ref(&shop);
            let one_by_one = JobDetails {
                revisions: stores.revisions(&shop).await.unwrap(),
                alias: stores.alias(&shop).await.unwrap(),
                says: stores.says_of(of).await.unwrap(),
                placements: stores.placements_of(of).await.unwrap(),
                spreads: stores.spreads_of(of).await.unwrap(),
                moving: stores.moving_in(&team(number)).await.unwrap(),
                domains: DomainStore::of_projects(&stores, &ids).await.unwrap(),
                routed: stores.routed(&ids).await.unwrap(),
                folder: stores.for_revision(&shop, &new).await.unwrap(),
            };
            assert_eq!(details, one_by_one);
            let JobDetails { revisions, says, placements, spreads, moving, domains, routed, .. } = &details;
            let sizes = [revisions.len(), says.len(), placements.len(), spreads.len(), moving.len()];
            assert_eq!((sizes, domains.len(), routed.len()), ([2, 1, 1, 1, 1], 2, 2), "{details:?}");
            assert_eq!(details.folder.unwrap().id.as_str(), format!("upl_{number}a"));
        }
        // Whoever else has the project: of the asking team it is no project.
        let theirs = stores.job_details(&team("1"), (&id("2", "a"), &rev("rev_2new")), &[]).await.unwrap();
        let JobDetails { revisions, alias, says, placements, spreads, folder, .. } = theirs;
        assert!(revisions.is_empty() && says.is_empty() && placements.is_empty() && spreads.is_empty());
        assert_eq!((alias.current(), folder), (None, None));
    });
}

/// Told of no folder, a server would build the project's repository in its place.
#[test]
fn a_folder_or_an_alias_that_does_not_read_back_fails_the_whole_as_it_does_by_itself() {
    run(async {
        let stores = two_teams().await;
        let (shop, new) = (id("1", "a"), rev("rev_1new"));
        let read = async || stores.job_details(&team("1"), (&shop, &new), &[]).await.unwrap_err();
        sqlx::query("UPDATE uploads SET place = 'attic'").execute(&stores.pool).await.unwrap();
        assert_eq!(read().await, stores.for_revision(&shop, &new).await.unwrap_err().to_string());
        sqlx::query("UPDATE aliases SET current = 'bad id'").execute(&stores.pool).await.unwrap();
        assert_eq!(read().await, stores.alias(&shop).await.unwrap_err().to_string());
    });
}

/// Told of nothing its own row holds, a server would build it again on another Node than its first build's (decision 0090).
/// Another row of its project's that does not read back is left out all the same.
#[test]
fn the_build_s_own_row_that_does_not_read_back_fails_the_whole_as_it_does_by_itself() {
    run(async {
        let stores = two_teams().await;
        let (shop, live, new) = (id("1", "a"), rev("rev_1live"), rev("rev_1new"));
        let broken = "UPDATE revisions SET promoted_from = 'bad id' WHERE id = 'rev_1live'";
        sqlx::query(broken).execute(&stores.pool).await.unwrap();
        let read = async |its| stores.job_details(&team("1"), (&shop, its), &[]).await;
        let by_itself = stores.revision(&shop, &live).await.unwrap_err().to_string();
        assert_eq!(read(&live).await.map(|details| details.revisions), Err(by_itself));
        let others: Vec<_> = read(&new).await.unwrap().revisions.into_iter().map(|r| r.id).collect();
        assert_eq!(others, [new]);
    });
}

/// Every table is read by the team, or by a project of the team's; and no secret is among what is read (decision 0265).
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone_and_for_no_secret() {
    let own = [
        ("project = (SELECT id FROM projects WHERE team = $1 AND id = $2)", "team = $1"),
        ("project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))", "team = $1"),
        (newest_routed!(ids_of_the_team!()), "routed WHERE team = $1"),
    ];
    let asked = own.into_iter().fold(DETAILS.to_owned(), |asked, (own, by)| asked.replace(own, by));
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 10, "{tables:#?}");
    for table in tables {
        assert!(table.contains("team = $1"), "{table}");
    }
    for secret in ["sealed", "archive", "storage_connections", "env"] {
        let mut words = DETAILS.split(|c: char| !c.is_alphanumeric() && c != '_');
        assert!(!words.any(|word| word.starts_with(secret) && word != "environment"), "{secret}");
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
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {DETAILS}"));
        let plan: Vec<String> = sqlx::query_scalar(explained)
            .bind("team_1")
            .bind("prj_1a")
            .bind("rev_1new")
            .fetch_all(&mut *asked)
            .await
            .unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
    });
}
