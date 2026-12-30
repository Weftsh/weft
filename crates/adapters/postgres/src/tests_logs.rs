//! Batches of many projects' log lines on a real Postgres: whole or not at all, and never in each other's way
//! (`specs/tla/LogBatches.tla`).

use std::time::Duration;

use weft_domain::ProjectId;
use weft_ports::{KEPT_BUILD_LINES, KEPT_BUILDS, KEPT_LOG_LINES, LogStore, LogStoreError, NewLogLine};
use weft_testkit::log_store::{build_line, line};
use weft_testkit::time_that_ran::Limit;

use super::metrics::on_each_row;
use super::{fresh, reconnect, run};
use crate::PgStores;

type Batch = Vec<(ProjectId, NewLogLine)>;

fn projects() -> impl DoubleEndedIterator<Item = ProjectId> {
    (0..50).map(|n| ProjectId::parse(&format!("prj_{n:02}")).unwrap())
}

/// Of each of fifty projects: two lines of its app, one of the build that is full, and one of a build `server` starts.
fn batch(server: &str) -> Batch {
    let of = |project: ProjectId| {
        let says = |n: u8| format!("{server} {n}");
        let starts = format!("rev_{server}");
        [
            line(&says(1), 2),
            build_line("rev_full", &says(2), 2),
            build_line(&starts, &says(3), 2),
            line(&says(4), 2),
        ]
        .map(|line| (project.clone(), line))
    };
    projects().flat_map(of).collect()
}

/// The same lines of each project in the same order, and the projects the other way round.
fn reversed(batch: &Batch) -> Batch {
    let of = |project: ProjectId| batch.iter().filter(move |(other, _)| *other == project).cloned();
    projects().rev().flat_map(of).collect()
}

/// Fifty projects with as many lines, as many builds, and as many lines of one of them, as are kept.
async fn full() -> PgStores {
    let (stores, ()) = fresh().await;
    let kept = |most: usize| i64::try_from(most).unwrap();
    let names: Vec<String> = projects().map(|project| project.to_string()).collect();
    for (statement, most) in [
        (
            "INSERT INTO log_lines (project, revision, process, at, text) \
             SELECT p, 'rev_full', 'web', 1, 'old' FROM generate_series(1, $2) n, UNNEST($1::text[]) p ORDER BY n",
            KEPT_LOG_LINES,
        ),
        (
            "INSERT INTO build_log_lines (project, revision, at, text) \
             SELECT p, 'rev_' || n, 1, 'old' FROM generate_series(2, $2) n, UNNEST($1::text[]) p ORDER BY n",
            KEPT_BUILDS,
        ),
        (
            "INSERT INTO build_log_lines (project, revision, at, text) \
             SELECT p, 'rev_full', 1, 'old' FROM generate_series(1, $2) n, UNNEST($1::text[]) p ORDER BY n",
            KEPT_BUILD_LINES,
        ),
    ] {
        sqlx::query(statement).bind(&names).bind(kept(most)).execute(&stores.pool).await.unwrap();
    }
    sqlx::query("ANALYZE log_lines, build_log_lines").execute(&stores.pool).await.unwrap();
    stores
}

/// What is kept of `project` that `server` sent: in its stream, in its full build, and in the build the server started.
async fn sent_by(stores: &PgStores, project: &ProjectId, server: &str) -> [Vec<String>; 3] {
    let build = async |revision: &str| stores.build_log(project, revision, 0, 10_000).await.unwrap();
    let kept = [
        stores.tail(project, 10_000).await.unwrap(),
        build("rev_full").await,
        build(&format!("rev_{server}")).await,
    ];
    kept.map(|lines| lines.into_iter().map(|l| l.text).filter(|text| text.starts_with(server)).collect())
}

/// How many rows there are of `project`: of its stream, of its full build, and how many builds.
async fn counts(stores: &PgStores, project: &ProjectId) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM log_lines WHERE project = $1), \
         count(*) FILTER (WHERE revision = 'rev_full'), count(DISTINCT revision) \
         FROM build_log_lines WHERE project = $1",
    )
    .bind(project.as_str())
    .fetch_one(&stores.pool)
    .await
    .unwrap()
}

const FULL: (i64, i64, i64) = (KEPT_LOG_LINES as i64, KEPT_BUILD_LINES as i64, KEPT_BUILDS as i64);

/// What `sent_by` finds of a server whose batch was kept once.
fn whole(server: &str) -> [Vec<String>; 3] {
    [&[1, 2, 3, 4][..], &[2], &[3]].map(|said| said.iter().map(|n| format!("{server} {n}")).collect())
}

/// Each row takes a millisecond, so that the two, through two control planes, are at it together.
#[test]
fn two_servers_that_send_lines_of_the_same_projects_at_once_are_both_kept_whole() {
    run(async {
        let stores = full().await;
        for table in ["log_lines", "build_log_lines"] {
            on_each_row(&stores, table, "INSERT OR DELETE", "PERFORM pg_sleep(0.001)").await;
        }
        let beside = reconnect(&stores).await;
        let (one, other) = (batch("srv_a"), reversed(&batch("srv_b")));
        assert_eq!(
            tokio::join!(stores.append_projects(one), beside.append_projects(other)),
            (Ok(()), Ok(()))
        );
        for project in projects() {
            for server in ["srv_a", "srv_b"] {
                assert_eq!(sent_by(&stores, &project, server).await, whole(server), "{server} of {project}");
            }
            let (lines, of_build, builds) = counts(&stores, &project).await;
            let least = lines >= FULL.0 && of_build >= FULL.1 && builds >= FULL.2;
            assert!(least, "{project} lost more than is past what it keeps: {lines} {of_build} {builds}");
        }
        // Whatever the two left to each other goes with the next lines.
        stores.append_projects(batch("srv_c")).await.unwrap();
        for project in projects() {
            assert_eq!(counts(&stores, &project).await, FULL, "{project}");
        }
    });
}

#[test]
fn old_lines_another_batch_is_dropping_are_left_to_it() {
    run(async {
        let stores = full().await;
        let mut other = stores.pool.begin().await.unwrap();
        for locks in [
            "SELECT 1 FROM log_lines WHERE project = 'prj_07' FOR UPDATE",
            "SELECT 1 FROM build_log_lines WHERE project = 'prj_07' FOR UPDATE",
        ] {
            sqlx::query(locks).execute(&mut *other).await.unwrap();
        }
        let kept = stores.append_projects(batch("srv_a"));
        Limit::of(Duration::from_secs(30)).wait_for(kept).await.expect("it waited for the other").unwrap();
        let held = ProjectId::parse("prj_07").unwrap();
        for project in projects() {
            let left = if project == held { (FULL.0 + 4, FULL.1 + 1, FULL.2 + 1) } else { FULL };
            assert_eq!(counts(&stores, &project).await, left, "{project}");
        }
        other.rollback().await.unwrap();
        stores.append_projects(batch("srv_b")).await.unwrap();
        assert_eq!(counts(&stores, &held).await, FULL, "the next batch drops what is left");
    });
}

/// The last statement fails, at a project past the middle, with all lines added and most of the old ones dropped.
#[test]
fn a_batch_that_fails_half_way_keeps_nothing_and_is_there_once_when_sent_again() {
    run(async {
        let stores = full().await;
        let fails = "IF OLD.project = 'prj_30' AND OLD.revision <> 'rev_full' THEN \
                     RAISE EXCEPTION 'the disk is full'; END IF";
        on_each_row(&stores, "build_log_lines", "DELETE", fails).await;
        let refused = stores.append_projects(batch("srv_a")).await;
        let LogStoreError::Unavailable(why) = refused.unwrap_err();
        assert!(why.contains("the disk is full"), "{why}");
        for project in projects() {
            let nothing: [Vec<String>; 3] = Default::default();
            assert_eq!(sent_by(&stores, &project, "srv_a").await, nothing, "{project}");
            assert_eq!(counts(&stores, &project).await, FULL, "{project}");
        }
        sqlx::query("DROP TRIGGER each_row ON build_log_lines").execute(&stores.pool).await.unwrap();
        stores.append_projects(batch("srv_a")).await.unwrap();
        for project in projects() {
            assert_eq!(sent_by(&stores, &project, "srv_a").await, whole("srv_a"), "{project}");
        }
    });
}

#[test]
fn a_batch_with_nothing_to_keep_asks_the_database_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.pool.pool().close().await;
        assert_eq!(stores.append_projects(Vec::new()).await, Ok(()));
    });
}
