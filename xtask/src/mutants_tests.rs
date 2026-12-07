use serde_json::json;

use super::*;

fn mutant(name: &str, summary: &str) -> Value {
    json!({ "scenario": { "Mutant": { "name": name, "package": "weft-domain" } }, "summary": summary })
}

fn baseline(summary: &str) -> Value {
    json!({ "scenario": "Baseline", "summary": summary })
}

#[test]
fn counts_a_timeout_as_caught_and_leaves_out_what_did_not_build() {
    let json = json!({ "outcomes": [
        baseline("Success"),
        mutant("a.rs:1: replace > with >=", "CaughtMutant"),
        mutant("a.rs:2: replace f with 0", "Timeout"),
        mutant("a.rs:3: delete !", "MissedMutant"),
        mutant("a.rs:4: replace -> u8 with 1", "Unviable"),
    ]});
    let found = outcomes(&json).unwrap();
    assert_eq!(found.missed, ["a.rs:3: delete !"]);
    assert_eq!((found.caught, found.timeouts, found.unviable), (1, 1, 1));
    let score = found.score();
    assert!((score - 200.0 / 3.0).abs() < 1e-9, "two of the three that built were caught: {score}");
}

#[test]
fn judges_nothing_when_the_unmutated_tests_fail() {
    let json = json!({ "outcomes": [baseline("Failure"), mutant("a.rs:1: x", "MissedMutant")] });
    let error = outcomes(&json).unwrap_err();
    assert!(error.contains("unmutated tests did not pass"), "{error}");
}

#[test]
fn refuses_an_outcome_it_does_not_know() {
    let json = json!({ "outcomes": [baseline("Success"), mutant("a.rs:1: x", "Exploded")] });
    assert!(outcomes(&json).unwrap_err().contains("Exploded"));
}

#[test]
fn a_shard_with_no_mutant_that_builds_takes_nothing_from_the_score() {
    assert!((Outcomes::default().score() - 100.0).abs() < 1e-9);
}

#[test]
fn judges_the_shards_of_a_run_together() {
    let dir = temp_dir();
    let write = |name: &str, list: Vec<Value>| {
        let folder = dir.join(name).join("mutants.out");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("outcomes.json"), json!({ "outcomes": list }).to_string()).unwrap();
        dir.join(name)
    };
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

/// A folder of this test's own under the system's temp folder.
fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-mutants-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
