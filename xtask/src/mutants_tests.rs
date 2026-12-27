use serde_json::json;

use super::*;

fn mutant(name: &str, summary: &str) -> Value {
    json!({ "scenario": { "Mutant": { "name": name, "package": "weft-domain" } }, "summary": summary })
}

fn baseline(summary: &str) -> Value {
    json!({ "scenario": "Baseline", "summary": summary })
}

/// What cargo-mutants writes once it is through its part.
fn ended(outcomes: &[Value]) -> Value {
    json!({ "outcomes": outcomes, "end_time": "2026-12-27T14:53:44.120874521Z" })
}

#[test]
fn counts_a_timeout_as_caught_and_leaves_out_what_did_not_build() {
    let json = ended(&[
        baseline("Success"),
        mutant("a.rs:1: replace > with >=", "CaughtMutant"),
        mutant("a.rs:2: replace f with 0", "Timeout"),
        mutant("a.rs:3: delete !", "MissedMutant"),
        mutant("a.rs:4: replace -> u8 with 1", "Unviable"),
    ]);
    let found = outcomes(&json).unwrap();
    assert_eq!(found.missed, ["a.rs:3: delete !"]);
    assert_eq!((found.caught, found.timeouts, found.unviable), (1, 1, 1));
    let score = found.score();
    assert!((score - 200.0 / 3.0).abs() < 1e-9, "two of the three that built were caught: {score}");
}

#[test]
fn judges_nothing_when_the_unmutated_tests_fail() {
    let json = ended(&[baseline("Failure"), mutant("a.rs:1: x", "MissedMutant")]);
    let error = outcomes(&json).unwrap_err();
    assert!(error.contains("unmutated tests did not pass"), "{error}");
}

#[test]
fn refuses_an_outcome_it_does_not_know() {
    let json = ended(&[baseline("Success"), mutant("a.rs:1: x", "Exploded")]);
    assert!(outcomes(&json).unwrap_err().contains("Exploded"));
}

#[test]
fn a_shard_with_no_mutant_that_builds_takes_nothing_from_the_score() {
    assert!((Outcomes::default().score() - 100.0).abs() < 1e-9);
}

#[test]
fn judges_the_shards_of_a_run_together() {
    let dir = temp_dir("together");
    let write = |name: &str, list: Vec<Value>| part(&dir, name, &ended(&list));
    let caught: Vec<Value> = (0..6).map(|i| mutant(&format!("c{i}"), "CaughtMutant")).collect();
    let one = write("one", [vec![baseline("Success")], caught].concat());
    let two =
        write("two", vec![baseline("Success"), mutant("m1", "MissedMutant"), mutant("m2", "MissedMutant")]);
    assert!(judge(std::slice::from_ref(&one)).is_ok(), "the first shard alone catches all it has");
    assert!(judge(std::slice::from_ref(&two)).is_err(), "the second alone catches none");
    assert!(judge(&[one.clone(), two.clone()]).is_ok(), "together, six of eight: 75%");
    let three = write("three", vec![baseline("Success"), mutant("m3", "MissedMutant")]);
    assert!(judge(&[one, two, three]).is_err(), "six of nine is under the floor");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A part that its job's limit stopped at mutant 400 of 673 leaves this, and nine of ten did on 27 December 2026
/// (#1481): the judge read them as whole parts.
#[test]
fn refuses_a_part_that_was_stopped_before_its_end_and_names_it() {
    let dir = temp_dir("stopped");
    let whole = part(&dir, "mutants-0", &ended(&[baseline("Success"), mutant("c0", "CaughtMutant")]));
    let mut stopped = ended(&[baseline("Success"), mutant("c1", "CaughtMutant")]);
    stopped["end_time"] = Value::Null;
    let stopped = part(&dir, "mutants-11", &stopped);
    let error = judge(&[whole.clone(), stopped]).unwrap_err().to_string();
    assert!(error.contains("mutants-11") && error.contains("before its end"), "{error}");

    let error = judge(&[whole, dir.join("mutants-12")]).unwrap_err().to_string();
    assert!(error.contains("mutants-12 holds no outcomes.json"), "a part that left nothing: {error}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Ten parts, set by hand for 3,583 mutants, were still ten at 6,725.
#[test]
fn a_domain_that_grows_gets_more_parts_and_no_fuller_ones() {
    for (count, wanted) in
        [(1, 1), (PER_PART, 1), (PER_PART + 1, 2), (10 * PER_PART, 10), (30 * PER_PART, 30)]
    {
        assert_eq!(parts(count).unwrap(), wanted, "{count} mutants");
    }
    assert!(parts(0).is_err(), "no mutants at all is a list that went wrong");
    // GitHub makes no more jobs than this of one matrix.
    let error = parts(MOST_PARTS * PER_PART + 1).unwrap_err().to_string();
    let (count, fit) = ((MOST_PARTS * PER_PART + 1).to_string(), (MOST_PARTS * PER_PART).to_string());
    assert!(
        error.contains(&count) && error.contains(&fit),
        "says how many there are and how many fit: {error}"
    );
}

#[test]
fn the_plan_is_what_the_workflow_makes_its_parts_of() {
    assert_eq!(planned(2 * PER_PART + 1).unwrap(), "of=3\nparts=[0,1,2]");
}

/// Three of the first parts that ran took 77 to 80 of their 100 minutes, on GitHub's slower runners: a part that is
/// full must end there with a quarter of its limit to spare, whichever of the two numbers somebody changes.
#[test]
fn a_full_part_ends_with_a_quarter_of_its_limit_to_spare() {
    const HEAVY: &str = include_str!("../../.github/workflows/heavy.yml");
    let (_, mutants) = HEAVY.split_once("\n  mutants:\n").unwrap();
    let (_, limit) = mutants.split_once("\n    timeout-minutes: ").unwrap();
    let limit: usize = limit.lines().next().unwrap().parse().unwrap();
    // Of run 52135942674: 398 mutants in 80 minutes, starting the job included.
    let slowest = (80 * PER_PART).div_ceil(398);
    assert!(4 * slowest <= 3 * limit, "{PER_PART} mutants take {slowest} of {limit} minutes");
}

/// All the tests that run at once, each at its ceiling, on the 16 GB of GitHub's runner: a quarter is the compilers'
/// and the system's.
#[test]
fn every_test_at_its_ceiling_at_once_fits_on_the_runner() {
    let tests = JOBS * TESTS_AT_ONCE;
    assert!(tests * CEILING_MB <= 12 * 1024, "{tests} tests of {CEILING_MB} MB");
}

/// `replace < with <= in fields` pushes to a list for ever (`crates/domain/src/run_timeline.rs`), and took its runner
/// with it. A program that does the same ends by itself under the ceiling the tests run under.
#[cfg(target_os = "linux")]
#[test]
fn what_allocates_without_end_is_ended_at_the_ceiling() {
    let runner = env().into_iter().find(|(name, _)| name.ends_with("_RUNNER")).unwrap().1;
    let words: Vec<&str> = runner.split(' ').collect();
    let under = |script: &str| {
        crate::test_programs::program(words[0])
            .args(&words[1..])
            .args(["bash", "-c", script])
            .output()
            .unwrap()
    };
    assert!(under("true").status.success());
    let endless = under("x=xxxxxxxxxxxxxxxx; while :; do x=$x$x; done");
    assert!(!endless.status.success());
    let said = String::from_utf8_lossy(&endless.stderr).into_owned();
    assert!(said.contains("cannot allocate"), "{said}");
}

/// Writes a part's `outcomes.json` as the workflow's artifact holds it, and gives its folder.
fn part(dir: &Path, name: &str, json: &Value) -> PathBuf {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("outcomes.json"), json.to_string()).unwrap();
    folder
}

/// A folder of one test's own under the system's temp folder.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-mutants-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
