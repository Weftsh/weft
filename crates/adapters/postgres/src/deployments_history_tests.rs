//! What is read of the newest deployments costs the same whatever was deployed before them, and is what it always was.

use sqlx::Arguments as _;
use sqlx::postgres::PgArguments;

use crate::PgStores;
use crate::deployments_standing::NEWEST;
use crate::keyed::IN_SERVICE_OFF;
use crate::tests::{fresh, run};
use crate::{project_list, project_metrics, routing_look};

/// A statement by its name, with what it is asked with.
type Asked = (&'static str, &'static str, PgArguments);

/// The blocks a statement touched, and its plan.
type Counted = (u64, Vec<String>);

/// The fewest times a statement is asked for its fewest blocks, and the most, for one that seems to grow. Beside other
/// tests that make tables Postgres forgets now and then what it knows of its own, and what it reads to know it again counts
/// for the statement that runs: that is gone when it is asked once more, and what goes through the history is not.
const PASSES: [usize; 2] = [3, 20];

fn projects() -> Vec<String> {
    (1..=100).map(|p| format!("prj_{p}")).collect()
}

macro_rules! arguments {
    ($($argument:expr),*) => {{
        let mut all = PgArguments::default();
        $(all.add($argument).unwrap();)*
        all
    }};
}

/// Every statement that reads the newest deployments, asked for the 100 projects of `team_1`, or for one of them.
fn statements() -> [Asked; 6] {
    [
        ("routed", routed!(), arguments!(projects())),
        ("standing", NEWEST, arguments!(projects())),
        ("in service off a key", IN_SERVICE_OFF, arguments!("new")),
        ("routing table", routing_look::TABLE, arguments!("team_1", 5_i64, "production", "retired", 5_i64)),
        ("project list", project_list::LIST, arguments!("team_1")),
        ("project metrics", project_metrics::PAGE, arguments!("team_1", 1_i64, "app1", None::<&str>)),
    ]
}

async fn change(stores: &PgStores, statement: &str) {
    // nosemgrep: sql-built-at-run-time -- this file's own statements
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned())).execute(&stores.pool).await.unwrap();
}

/// A team of 100 projects, the app of each on its way to another server. Each made `replaced` builds of production before
/// the one it serves, and one preview.
async fn with_history(replaced: u32) -> PgStores {
    let (stores, ()) = fresh().await;
    change(
        &stores,
        &format!(
            "INSERT INTO projects (id, team, name, repo, created_at) \
             SELECT 'prj_' || p, 'team_1', 'app' || p, 'acme/app', 1 FROM generate_series(1, 100) p;
             INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, \
             booked_at, changed_at) SELECT 'mov_' || p, 'team_1', 'prj_' || p, 'production', 'srv_a', 'srv_b', 512, \
             'booked', 'person', 1, 1 FROM generate_series(1, 100) p;
             INSERT INTO revisions (id, project, branch, status, created_at, environment, commit_message) \
             SELECT 'rev_' || p || '_' || n, 'prj_' || p, 'main', 'ready', 1, 'production', repeat('why ', 100) \
             FROM generate_series(0, {replaced}) n, generate_series(1, 100) p;
             INSERT INTO revisions (id, project, branch, status, created_at, environment) \
             SELECT 'rev_' || p || '_new', 'prj_' || p, 'new', 'ready', 1, 'preview' FROM generate_series(1, 100) p;
             INSERT INTO aliases (project, current, previous, keep, version) \
             SELECT 'prj_' || p, 'rev_' || p || '_{replaced}', '{{}}', 5, 1 FROM generate_series(1, 100) p;
             ANALYZE projects; ANALYZE moves; ANALYZE revisions; ANALYZE aliases"
        ),
    )
    .await;
    stores
}

/// The blocks Postgres touched to answer, those it wrote to disk to sort included: the first line of the plan that
/// counts them is of the whole statement.
async fn blocks(stores: &PgStores, (_, statement, asked): Asked) -> Counted {
    // nosemgrep: sql-built-at-run-time -- this crate's own statements, explained
    let explained = sqlx::AssertSqlSafe(format!("EXPLAIN (ANALYZE, BUFFERS) {statement}"));
    let plan: Vec<String> = sqlx::query_scalar_with(explained, asked).fetch_all(&stores.pool).await.unwrap();
    let counted = plan.iter().find(|line| line.trim_start().starts_with("Buffers:")).unwrap();
    let blocks =
        counted.split([' ', ',']).filter_map(|word| word.split_once('=')?.1.parse::<u64>().ok()).sum();
    (blocks, plan)
}

/// Whether a statement that touches `few` blocks after 10 builds, and `many` after 400, goes through them.
fn grows(few: u64, many: u64) -> bool {
    many > few * 2 && many >= few + 50
}

/// The fewest blocks that `ask` counts, over as many times as `PASSES` says. `few` is what it counted after fewer builds.
async fn fewest(few: Option<u64>, ask: impl AsyncFn() -> Counted) -> Counted {
    let mut fewest = ask().await;
    for asked in 1..PASSES[1] {
        if asked >= PASSES[0] && !few.is_some_and(|few| grows(few, fewest.0)) {
            break;
        }
        let again = ask().await;
        if again.0 < fewest.0 {
            fewest = again;
        }
    }
    fewest
}

/// What is wrong with a statement that goes through the history, if it does.
async fn grown(short: &PgStores, long: &PgStores, asked: Asked) -> Option<String> {
    let (few, _) = fewest(None, async || blocks(short, asked.clone()).await).await;
    let (many, plan) = fewest(Some(few), async || blocks(long, asked.clone()).await).await;
    grows(few, many).then(|| format!("{}: {few} blocks, then {many}: {plan:#?}", asked.0))
}

#[test]
fn reads_as_much_after_400_builds_as_after_10() {
    run(async {
        let (short, long) = (with_history(10).await, with_history(400).await);
        let mut wrong = Vec::new();
        for asked in statements() {
            wrong.extend(grown(&short, &long, asked).await);
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));

        let old_way = grown(&short, &long, ("the old way", EVERY_ROUTED, arguments!(projects()))).await;
        assert!(old_way.is_some(), "one that goes through every deployment is not told from the others");
    });
}

/// The run that failed for what other tests did counted 306 blocks once, where 26 are the statement's own.
#[test]
fn a_count_with_the_catalog_in_it_is_no_growth_and_one_that_stays_is() {
    run(async {
        for (counts, many) in [(&[306, 26][..], 26), (&[306, 306, 306, 306, 26], 26), (&[306], 306)] {
            let asked = std::cell::Cell::new(0);
            let ask = async || {
                let nth = asked.replace(asked.get() + 1);
                (*counts.get(nth).unwrap_or(counts.last().unwrap()), Vec::new())
            };
            assert_eq!(fewest(Some(26), ask).await.0, many, "{counts:?}");
            assert!(asked.get() >= PASSES[0] && asked.get() <= PASSES[1], "{counts:?}: {asked:?}");
            assert_eq!(grows(26, many), many == 306);
        }
    });
}

/// What `routed!` was before: it goes through every deployment there is.
const EVERY_ROUTED: &str = "SELECT id FROM (SELECT DISTINCT ON (project, branch) * FROM revisions \
    WHERE project = ANY($1) AND status = 'ready' AND promoted_from IS NULL AND removed_at IS NULL \
    ORDER BY project, branch, seq DESC) newest ORDER BY seq DESC";

/// 4 projects of 300 deployments on 7 branches, among them some that failed, were promoted from a preview or were
/// removed, the last of a branch too. One branch was removed whole.
const MIXED: &str = "INSERT INTO revisions (id, project, branch, status, created_at, environment, promoted_from, \
    removed_at, removed_by, app_key) \
    SELECT 'rev_' || n, 'prj_' || n % 4, (ARRAY['main', 'Main', 'a/b', 'a-b', 'é', '', 'gone'])[1 + n % 7], \
    CASE WHEN n % 5 = 0 THEN 'failed' WHEN n % 11 = 0 THEN 'building' ELSE 'ready' END, 1, 'preview', \
    CASE WHEN n % 3 = 0 THEN 'rev_1' END, CASE WHEN n % 13 < 4 OR n % 7 = 6 THEN 1 END, \
    CASE WHEN n % 13 < 4 OR n % 7 = 6 THEN 'ada' END, CASE WHEN n % 2 = 0 THEN 'new' END \
    FROM generate_series(1, 1200) n; \
    INSERT INTO aliases (project, current, previous, keep, version) VALUES \
    ('prj_0', 'rev_4', '{}', 5, 1), ('prj_1', 'rev_5', '{}', 5, 1), ('prj_2', NULL, '{}', 5, 1)";

/// What each statement was before it left out what was deployed before, by the plainest words for it.
#[test]
fn gives_what_going_through_every_deployment_gives() {
    run(async {
        let (stores, ()) = fresh().await;
        change(&stores, MIXED).await;
        // One is named twice, one was never deployed, and `prj_3` is not asked for.
        let asked = ["prj_2", "prj_0", "prj_2", "prj_none", "prj_1"];

        let given: Vec<String> = sqlx::query_scalar(concat!("SELECT id FROM (", routed!(), ") r"))
            .bind(asked)
            .fetch_all(&stores.pool)
            .await
            .unwrap();
        let every: Vec<String> =
            sqlx::query_scalar(EVERY_ROUTED).bind(asked).fetch_all(&stores.pool).await.unwrap();
        assert_eq!(given, every);
        assert_eq!(given.len(), 18, "6 branches of each of 3 projects");

        // nosemgrep: sql-built-at-run-time -- this crate's own statement
        let newest = sqlx::AssertSqlSafe(format!("SELECT id FROM ({NEWEST}) r ORDER BY project"));
        let given: Vec<String> =
            sqlx::query_scalar(newest).bind(asked).fetch_all(&stores.pool).await.unwrap();
        assert_eq!(given, ["rev_1200", "rev_1197", "rev_1198"], "the last of each, whatever became of it");

        let given: Vec<(String, String)> =
            sqlx::query_as(IN_SERVICE_OFF).bind("new").fetch_all(&stores.pool).await.unwrap();
        let every: Vec<(String, String)> = sqlx::query_as(
            "SELECT project, id FROM revisions WHERE app_key IS DISTINCT FROM $1 AND (\
             id IN (SELECT current FROM aliases WHERE current IS NOT NULL) \
             OR id IN (SELECT DISTINCT ON (project, branch) id FROM revisions WHERE status = 'ready' \
             AND promoted_from IS NULL AND removed_at IS NULL ORDER BY project, branch, seq DESC)) ORDER BY project, id",
        )
        .bind("new")
        .fetch_all(&stores.pool)
        .await
        .unwrap();
        assert_eq!(given, every);
        assert!(
            given.contains(&("prj_1".to_owned(), "rev_5".to_owned())),
            "one in production that failed: {given:?}"
        );
    });
}
