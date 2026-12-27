//! The queue as a claim's look says it, against what the queue's own calls find; and what the tests of the parts of a
//! routing table share.

use weft_domain::{TeamId, Timestamp};
use weft_ports::{JobQueue, ProjectStore, StorageStore, UNTOLD_AFTER};
use weft_testkit::TracedEvent;
use weft_testkit::project_store::project;

use super::*;
use crate::tests::{fresh, run};

/// Each part by itself, as its tests read it.
pub(crate) const PLACES: &str = concat!("SELECT ", places!());
pub(crate) const OPENERS: &str = concat!("SELECT ", openers!());
pub(crate) const SERVING: &str = concat!("SELECT ", serving!());

/// A word said before the first is read no longer, and a link that ran out at the second is not named.
pub(crate) const SINCE: RoutingSince =
    RoutingSince { words: Timestamp::from_millis(5), links: Timestamp::from_millis(5) };

/// Now, a minute after a build that ended then may be handed out as untold.
const NOW: Timestamp = Timestamp::from_millis(100_000);

/// Which of `tables` have a row that `said` calls unreadable.
pub(crate) fn unread<'a>(said: &[TracedEvent], tables: &[&'a str]) -> Vec<&'a str> {
    let of = |table: &str| {
        said.iter().filter_map(|said| said.fields.get("error")?.split('`').nth(1)).any(|of| of == table)
    };
    tables.iter().copied().filter(|table| of(table)).collect()
}

/// How Postgres reads what a claim looks at.
pub(crate) async fn explained(stores: &PgStores) -> Vec<String> {
    let mut asked = stores.pool.pool().acquire().await.unwrap();
    // An empty table is read whole: that says nothing of what a full one does.
    sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
    // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
    let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {LOOK}"));
    let (one, two) = ("team_1", 5_i64);
    let explained = sqlx::query_scalar(explained).bind(one).bind(two).bind("production").bind("retired");
    explained.bind(5_i64).bind(6_i64).bind(7_i64).fetch_all(&mut *asked).await.unwrap()
}

/// `#` is the team's number. Of its jobs one waits, one is held, one ran out with attempts left, one does not read back
/// and one is of a project that does not. Two ended: one is told, and one a server ended is not, but not for long.
const JOBS: &str = "INSERT INTO jobs (id, work_key, kind, project, revision, repo, branch, environment, state, holder, \
    lease_until, attempts, max_attempts, renewals, max_renewals, created_at, ahead, untold_since) VALUES \
    ('job_#again', 'k#1', 'build', 'prj_#a', 'rev_#1', 'acme/a', 'main', 'production', 'leased', 'srv_a', 100000, 1, 3, 0, 9, 1, false, NULL), \
    ('job_#held', 'k#2', 'build', 'prj_#a', 'rev_#2', 'acme/a', 'main', 'production', 'leased', 'srv_a', 100001, 1, 3, 0, 9, 1, false, NULL), \
    ('job_#waits', 'k#3', 'build', 'prj_#b', 'rev_#3', 'acme/b', 'main', 'production', 'queued', NULL, NULL, 0, 3, 0, 9, 1, false, NULL), \
    ('job_#unread', 'k#4', 'build', 'prj_#b', 'rev_#4', 'not a repository', 'main', 'production', 'queued', NULL, NULL, 0, 3, 0, 9, 1, false, NULL), \
    ('job_#odd', 'k#5', 'build', 'prj_#bad', 'rev_#5', 'acme/c', 'main', 'production', 'queued', NULL, NULL, 0, 3, 0, 9, 1, false, NULL), \
    ('job_#told', 'k#6', 'build', 'prj_#a', 'rev_#6', 'acme/a', 'main', 'production', 'succeeded', 'srv_a', NULL, 1, 3, 0, 9, 1, false, NULL), \
    ('job_#ended', 'k#7', 'build', 'prj_#a', 'rev_#7', 'acme/a', 'main', 'production', 'succeeded', 'srv_a', NULL, 1, 3, 0, 9, 1, false, 40001)";

async fn change(stores: &PgStores, statement: &str) -> u64 {
    // nosemgrep: sql-built-at-run-time -- this file's own statements
    let statement = sqlx::AssertSqlSafe(statement.to_owned());
    sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected()
}

/// Two teams that have the same, the second with a bucket.
async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for id in ["a", "b", "bad"] {
            let made = project(&format!("prj_{number}{id}"), &format!("team_{number}"), id);
            ProjectStore::create(&stores, made).await.unwrap();
        }
        assert_eq!(change(&stores, &JOBS.replace('#', number)).await, 7);
    }
    let odd = "UPDATE projects SET repo = 'not a repository' WHERE name = 'bad'";
    assert_eq!(change(&stores, odd).await, 2);
    let bucket = "INSERT INTO storage_connections (team, endpoint, region, bucket, prefix, access_key, sealed_secret, \
                  connected_at) VALUES ('team_2', 'https://s3.example', 'eu', 'builds', '', 'key', '', 1)";
    assert_eq!(change(&stores, bucket).await, 1);
    stores
}

async fn look(stores: &PgStores, team: &TeamId) -> QueueLook {
    let (read, queue) = stores.routing_look(team, SINCE, NOW).await.unwrap();
    assert_eq!(read, stores.routing_read(team, SINCE).await.unwrap(), "the table is the one read by itself");
    queue
}

#[test]
fn a_look_finds_the_jobs_of_its_team_that_wait_and_whether_it_has_a_bucket() {
    run(async {
        let stores = two_teams().await;
        for (number, bucket) in [("1", false), ("2", true)] {
            let team = TeamId::parse(&format!("team_{number}")).unwrap();
            let queue = look(&stores, &team).await;
            let ids: Vec<&str> = queue.waiting.iter().map(|job| job.id.as_str()).collect();
            assert_eq!(ids, [format!("job_{number}again"), format!("job_{number}waits")]);
            let ours = ProjectStore::list(&stores, &team).await.unwrap();
            let ours: Vec<ProjectId> = ours.into_iter().map(|project| project.id).collect();
            assert_eq!(queue.waiting, stores.waiting(&ours, NOW).await.unwrap());
            assert_eq!((queue.bucket, queue.to_carry_on), (bucket, false));
            let connected = StorageStore::connected(&stores).await.unwrap().contains(&team);
            assert_eq!(connected, bucket);
        }
        let nobody = look(&stores, &TeamId::parse("team_3").unwrap()).await;
        assert_eq!(nobody, QueueLook::default());
    });
}

/// `specs/tla/Deploys.tla` has any server's claim end a build whose own server is gone: a look that missed one would
/// leave its deployment building for good.
#[test]
fn a_look_of_any_team_says_to_carry_on_what_expire_and_untold_hand_out_and_nothing_else() {
    run(async {
        let stores = two_teams().await;
        let nobody = TeamId::parse("team_3").unwrap();
        // The last attempt ran out, now and in an instant; one ended a minute ago, and an instant less.
        let cases = [
            ("UPDATE jobs SET attempts = 3 WHERE id = 'job_1again'", true),
            ("UPDATE jobs SET attempts = 3 WHERE id = 'job_1held'", false),
            ("UPDATE jobs SET untold_since = 40000 WHERE id = 'job_1ended'", true),
            ("UPDATE jobs SET untold_since = 40001 WHERE id = 'job_1ended'", false),
        ];
        assert_eq!(NOW.minus(UNTOLD_AFTER).as_millis(), 40_000);
        for (statement, found) in cases {
            assert_eq!(change(&stores, statement).await, 1);
            let queue = look(&stores, &nobody).await;
            assert_eq!((queue.to_carry_on, queue.may_give(false)), (found, found), "{statement}");
            let mut over = stores.expire(NOW).await.unwrap();
            over.extend(stores.untold(NOW).await.unwrap());
            assert_eq!(!over.is_empty(), found, "{statement}: {over:?}");
            assert!(!look(&stores, &nobody).await.to_carry_on, "handed out once: {statement}");
        }
    });
}

#[test]
fn a_run_that_waits_is_nothing_for_an_agent_too_old_to_run_it() {
    run(async {
        let stores = two_teams().await;
        let run =
            "UPDATE jobs SET kind = 'run', command = 'ls', run_server = 'srv_a' WHERE id = 'job_1waits'";
        assert_eq!(change(&stores, run).await, 1);
        let team = TeamId::parse("team_1").unwrap();
        assert!(look(&stores, &team).await.may_give(false), "a build waits beside it");
        assert_eq!(change(&stores, "DELETE FROM jobs WHERE id = 'job_1again'").await, 1);
        let queue = look(&stores, &team).await;
        assert_eq!((queue.waiting.len(), queue.may_give(false), queue.may_give(true)), (1, false, true));
    });
}

/// Of one moment is what one statement reads (`specs/tla/SpreadTable.tla`). Every team's jobs are asked about as a yes
/// or a no.
#[test]
fn a_look_is_one_statement_that_has_every_part_of_a_table() {
    let queue = LOOK.strip_prefix(TABLE).unwrap();
    for part in [PLACES, OPENERS, SERVING] {
        assert!(TABLE.contains(part.strip_prefix("SELECT ").unwrap()), "{part}");
    }
    assert!(!LOOK.contains(';') && TABLE.starts_with("SELECT "), "{LOOK}");
    for read in queue.split(" FROM jobs WHERE ").skip(1) {
        let own = read.starts_with("project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))");
        assert!(own || queue.contains(&format!("EXISTS (SELECT 1 FROM jobs WHERE {read}")), "{read}");
    }
}

#[test]
fn a_look_reads_the_queue_by_its_indexes() {
    run(async {
        let (stores, ()) = fresh().await;
        let plan = explained(&stores).await;
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        for index in ["jobs_open_", "jobs_leased_until", "jobs_untold", "storage_connections_pkey"] {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
