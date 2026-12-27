//! That one pass of each of the control plane's loops reads as much of the database however long its projects have been
//! deploying. Its trips (`LOOPS`) do not say: a pass that makes one, and goes through every deployment ever made in it,
//! makes one.

use std::collections::BTreeMap;

use super::super::relay::{new_database, rows, run};
use super::passes::{Now, World};
use super::{LOOPS, Row};

/// The blocks each statement touched in one pass, by the number Postgres has for it, or by its words.
type Blocks = BTreeMap<String, u64>;

/// Each loop with a statement that does go through them, and the open issues that mend it. It only gets shorter.
const GROWS: [(&str, &[u32]); 0] = [];

/// How many deployments each project made before the one it serves: a short history, and a long one.
const HISTORIES: [u32; 2] = [10, 400];

/// Two teams of fifty: with fewer projects a pass over every deployment is too few blocks to tell from none.
const TEAMS: (usize, usize) = (2, 50);

/// How many blocks more are too few to tell from none, however many times as many they are.
const MORE: u64 = 50;

/// The fewest passes a statement's fewest blocks are taken of, and the most, for a loop that seems to grow. Beside other
/// tests that make databases Postgres forgets now and then what its tables are, and what it reads to know it again counts
/// for the statement that comes next: that is gone in another pass, and what goes through the history is not.
const PASSES: [usize; 2] = [3, 20];

/// The same database has first the one history and then the other. Two made alike are not alike: how their rows lie decides
/// how Postgres reads the small tables, and in 7 runs of 18 a statement that asks for no deployment was refused.
#[tokio::test]
async fn no_pass_reads_more_for_projects_that_deployed_four_hundred_times() {
    let database = new_database("loops_history").await;
    // Otherwise a connection makes other plans from a statement's sixth run on, and which one a pass gets is chance.
    let name = database.rsplit('/').next().unwrap();
    run(&database, &format!("ALTER DATABASE {name} SET plan_cache_mode = force_custom_plan")).await;
    let mut world = World::on(&database, TEAMS.0, TEAMS.1).await;
    let counts = Counts::of(&database).await;
    let mut names = LOOPS.map(|(name, ..): Row| name);
    names.sort_by_key(|name| Now::of(name));
    let mut both = Vec::new();
    for alike in names.chunk_by(|one, next| Now::of(one) == Now::of(next)) {
        world.becomes(Now::of(alike[0])).await;
        // Or Postgres does it by itself between the two histories, and may read a table another way from then on.
        run(&database, "VACUUM (ANALYZE)").await;
        let short = passes(&world, &counts, alike, HISTORIES[0], &[]).await;
        let long = passes(&world, &counts, alike, HISTORIES[1], &short).await;
        both.extend(alike.iter().zip(short.into_iter().zip(long)));
    }
    let words = counts.words().await;
    let mut wrong = String::new();
    for (name, (short, long)) in both {
        let [short, long] = [short, long].map(|blocks| said(&blocks, &words));
        assert!(!short.is_empty() && !long.is_empty(), "Postgres counted no statement of the {name} loop");
        let sum = |blocks: &Blocks| blocks.values().sum::<u64>();
        println!("{name:>27} {:>6} {:>6}", sum(&short), sum(&long));
        let mended_by = GROWS.iter().find(|(grows, _)| grows == name).map(|(_, issues)| *issues);
        wrong.extend(verdict(name, &grown(&short, &long), mended_by));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// What one pass of each of the loops called `names` touches where each project made `deployments` before the one it
/// serves. `short` is what it touched with fewer.
async fn passes(
    world: &World,
    counts: &Counts,
    names: &[&str],
    deployments: u32,
    short: &[Blocks],
) -> Vec<Blocks> {
    deployed_before(&counts.database, deployments).await;
    let mut touched = Vec::new();
    for (nth, name) in names.iter().enumerate() {
        // Its connections have its statements prepared after this, as they have once it runs.
        world.count(name).await;
        let mut fewest = Blocks::new();
        let mut before = counts.read().await;
        for made in 1..=PASSES[1] {
            world.pass(name).await;
            world.all_given_back().await;
            let after = counts.read().await;
            for (statement, blocks) in since(&before, &after) {
                fewest.entry(statement).and_modify(|few| *few = blocks.min(*few)).or_insert(blocks);
            }
            before = after;
            let seems_to_grow = short.get(nth).is_some_and(|short| !grown(short, &fewest).is_empty());
            if made >= PASSES[0] && !seems_to_grow {
                break;
            }
        }
        touched.push(fewest);
    }
    touched
}

/// Gives each project with a production `deployments` it made before, and none but those: of 20, 19 are builds that
/// production has replaced, and one is a preview that is removed and whose build is cleared from the team's bucket. A
/// history of removed ones alone hides a pass that throws the others away.
async fn deployed_before(database: &str, deployments: u32) {
    let made = format!(
        "INSERT INTO revisions (id, project, branch, status, created_at, seq, environment, \
         removed_at, removed_by, bucket_first_at, bucket_last_at) \
         SELECT 'rev_before_' || p.nth || '_' || n, p.project, CASE WHEN gone IS NULL THEN 'main' ELSE 'b' || n END, \
         'ready', 1, -(n * 1000 + p.nth), CASE WHEN gone IS NULL THEN 'production' ELSE 'preview' END, \
         gone, CASE WHEN gone IS NOT NULL THEN 'octocat' END, gone, gone \
         FROM (SELECT project, row_number() OVER (ORDER BY project) AS nth FROM aliases WHERE current IS NOT NULL) p, \
         generate_series(1, {deployments}) n, LATERAL (SELECT CASE WHEN n % 20 = 0 THEN 1 END AS gone) g"
    );
    let steps =
        ["DELETE FROM revisions WHERE seq < 0", "VACUUM FULL revisions", &made, "VACUUM (ANALYZE) revisions"];
    for step in steps {
        run(database, step).await;
    }
    let made = rows(database, "SELECT count(*) FROM revisions WHERE seq < 0").await;
    assert_eq!(made, [[(deployments as usize * TEAMS.0 * TEAMS.1).to_string()]]);
}

/// What Postgres itself counts of each statement in one database.
struct Counts {
    database: String,
    /// How often Postgres had thrown statements away, those of every database at once, to have room for others.
    thrown_away: Vec<Vec<String>>,
}

impl Counts {
    async fn of(database: &str) -> Self {
        let preloaded = rows(database, "SHOW shared_preload_libraries").await;
        assert!(
            preloaded[0][0].contains("pg_stat_statements"),
            "this Postgres does not count what a statement reads: start it with \
             shared_preload_libraries=pg_stat_statements, as `cargo xtask` does"
        );
        run(database, "CREATE EXTENSION pg_stat_statements").await;
        Self { database: database.to_owned(), thrown_away: thrown_away(database).await }
    }

    /// How often each statement ran since the database was made, and the blocks it touched. Without its words, which
    /// Postgres reads from disk for every database it has.
    async fn read(&self) -> BTreeMap<String, [u64; 2]> {
        let asked = "s.queryid, sum(s.calls), sum(s.shared_blks_hit + s.shared_blks_read)";
        let counted = self.ask(asked, false).await;
        let number = |text: &String| text.parse().unwrap();
        counted.iter().map(|row| (row[0].clone(), [number(&row[1]), number(&row[2])])).collect()
    }

    /// The words of each statement.
    async fn words(&self) -> BTreeMap<String, String> {
        let words = self.ask("s.queryid, min(s.query)", true).await;
        assert_eq!(
            thrown_away(&self.database).await,
            self.thrown_away,
            "Postgres threw counted statements away: start it with a higher pg_stat_statements.max"
        );
        let one_line = |sql: &str| sql.split_whitespace().collect::<Vec<_>>().join(" ");
        words.iter().map(|row| (row[0].clone(), one_line(&row[1]))).collect()
    }

    async fn ask(&self, what: &str, words: bool) -> Vec<Vec<String>> {
        let of_this = "s.dbid = (SELECT oid FROM pg_database WHERE datname = current_database())";
        let from = format!("FROM pg_stat_statements({words}) s WHERE {of_this} GROUP BY s.queryid");
        rows(&self.database, &format!("SELECT {what} {from}")).await
    }
}

/// The blocks of each statement that ran between two reads of `Counts`.
fn since(before: &BTreeMap<String, [u64; 2]>, after: &BTreeMap<String, [u64; 2]>) -> Blocks {
    let ran = after.iter().filter_map(|(statement, [calls, blocks])| {
        let [calls_before, blocks_before] = before.get(statement).copied().unwrap_or_default();
        (*calls > calls_before).then(|| (statement.clone(), blocks - blocks_before))
    });
    ran.collect()
}

/// `blocks` by the words of each statement, without those `Counts` asked itself.
fn said(blocks: &Blocks, words: &BTreeMap<String, String>) -> Blocks {
    let mut said = Blocks::new();
    for (statement, blocks) in blocks {
        if !words[statement].contains("pg_stat_statements") {
            *said.entry(words[statement].clone()).or_default() += blocks;
        }
    }
    said
}

async fn thrown_away(database: &str) -> Vec<Vec<String>> {
    rows(database, "SELECT dealloc FROM pg_stat_statements_info").await
}

/// Whether a statement that touches `few` blocks with the short history, and `many` with the long, goes through it.
fn grows(few: u64, many: u64) -> bool {
    many > few * 2 && many >= few + MORE
}

/// Each statement that goes through the history, with both its numbers.
fn grown<'a>(short: &Blocks, long: &'a Blocks) -> Vec<(&'a str, u64, u64)> {
    let both = long.iter().map(|(sql, many)| (sql.as_str(), short.get(sql).copied().unwrap_or(0), *many));
    both.filter(|(_, few, many)| grows(*few, *many)).collect()
}

/// What is wrong with a pass of the loop called `name` whose statements in `grown` go through the history, if anything,
/// where `GROWS` names the issues `mended_by`.
fn verdict(name: &str, grown: &[(&str, u64, u64)], mended_by: Option<&[u32]>) -> Option<String> {
    match (grown, mended_by) {
        ([], None) => None,
        ([], Some(issues)) => Some(format!(
            "\nNo statement of the {name} loop goes through every deployment any more: take it off GROWS ({issues:?}).\n"
        )),
        (_, Some(issues)) if !issues.is_empty() => None,
        _ => {
            let [few, many] = HISTORIES;
            let statements: String = grown
                .iter()
                .map(|(sql, short, long)| format!("  {short} blocks, then {long}: {sql}\n"))
                .collect();
            Some(format!(
                "\nA pass of the {name} loop goes through every deployment ever made. With {few} old ones a project, \
                 then with {many}:\n{statements}\
                 Read only what the pass needs, through an index that holds nothing else. Look at the plan on a filled, \
                 analyzed table: EXPLAIN (ANALYZE, BUFFERS), without enable_seqscan = off. Where an open issue mends it, \
                 name that issue in GROWS.\n"
            ))
        }
    }
}

#[test]
fn a_statement_that_touches_twice_the_blocks_and_fifty_more_is_refused() {
    for (few, many, refused) in [
        (200, 815, true),
        (0, 50, true),
        (500, 600, false),
        (3, 6, false),
        (4, 22, false),
        (100, 200, false),
        (209, 210, false),
    ] {
        let blocks = |touched| Blocks::from([("SELECT 1".to_owned(), touched)]);
        let grown = grown(&blocks(few), &blocks(many)).len();
        assert_eq!(grown, usize::from(refused), "{few}, then {many}");
    }
    let only_then = Blocks::from([("SELECT 2".to_owned(), 90)]);
    assert_eq!(grown(&Blocks::new(), &only_then), [("SELECT 2", 0, 90)]);
}

#[test]
fn a_loop_that_grows_is_refused_unless_an_issue_is_named_and_one_that_no_longer_does_is_too() {
    let grown = [("SELECT every deployment", 200, 815)];
    let said = verdict("gardener", &grown, None).unwrap();
    for part in
        ["the gardener loop", "200 blocks, then 815: SELECT every deployment", "name that issue in GROWS"]
    {
        assert!(said.contains(part), "{said}");
    }
    assert_eq!(verdict("gardener", &grown, Some(&[])), Some(said), "no issue named");
    assert_eq!(verdict("gardener", &grown, Some(&[1])), None);
    assert_eq!(verdict("gardener", &[], None), None);
    assert!(verdict("gardener", &[], Some(&[1])).unwrap().contains("take it off GROWS"));
}

#[test]
fn every_loop_that_may_grow_is_one_that_is_counted() {
    for (name, _) in GROWS {
        assert!(LOOPS.iter().any(|(counted, ..)| *counted == name), "no {name} loop in LOOPS");
    }
}
