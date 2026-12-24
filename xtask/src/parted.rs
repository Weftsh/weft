//! One part of the Rust tests when CI splits them over runners. nextest puts each test in a part by a hash of its name,
//! and every scenario of `specs/features` is in one test: all of them were in one part, which took a minute and a half
//! longer than the other. So that test runs in every part, told which of the scenarios are its own, beside the part's
//! share of the other tests.

use std::path::Path;

use crate::Result;
use crate::gates::{command, has_tool, run_with};
use crate::legs::Part;
use crate::metadata::cargo;
use crate::rust_tests::leaving_out;

pub(crate) const NEEDS_NEXTEST: &str = "a part of the tests needs cargo-nextest";
/// The crate that runs the scenarios, its one test that does, and what tells it its part (`crates/features/src/part.rs`).
pub(crate) const SCENARIOS_CRATE: &str = "weft-features";
const SCENARIOS_TEST: &str = "run::every_user_promise_in_specs_features_holds";
const PART_VAR: &str = "WEFT_FEATURE_PART";
/// What the line starts with that says how many scenarios the part had.
const HOW_MANY: &str = "specs/features, part ";

/// Runs the tests of `selected` that fall in `part`, and the part's scenarios beside them, leaving out the tests in one of
/// the modules `skip` names. Both run to their end, and either fails it.
pub(crate) fn run(
    root: &Path,
    selected: &[String],
    env: &[(&str, &str)],
    part: Part,
    skip: &[&str],
) -> Result {
    let cargo = cargo();
    if !has_tool(&cargo, &["nextest", "--version"]) {
        return Err(NEEDS_NEXTEST.into());
    }
    // Built once, before either starts: the same crates for both, so that neither builds one again.
    let build = ["nextest", "run", "--no-run", "--locked"];
    run_with(
        root,
        &cargo,
        &build.into_iter().chain(selected.iter().map(String::as_str)).collect::<Vec<_>>(),
        env,
    )?;

    let name = part.to_string();
    let told: Vec<(&str, &str)> = env.iter().copied().chain([(PART_VAR, name.as_str())]).collect();
    let (others, scenarios) = (others(selected, part, skip), scenarios(selected));
    let mut beside = command(root, &cargo, &borrowed(&scenarios), &told)?;
    let (others, scenarios) = std::thread::scope(|scope| {
        // Held until the others are through, so that the lines of the two are not mixed.
        let beside = scope.spawn(move || beside.output());
        let others = run_with(root, &cargo, &borrowed(&others), env);
        (others, beside.join())
    });
    let ran = scenarios.map_err(|_| "the run of the scenarios was lost")??;
    let said = [ran.stdout, ran.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    println!("\nthe scenarios of specs/features, which ran beside the tests above:");
    if ran.status.success() {
        said.lines().filter(|line| tells(line)).for_each(|line| println!("{line}"));
        return others;
    }
    println!("{said}");
    let failed = format!("the scenarios of specs/features, part {name}, exited with {}", ran.status);
    Err(others.err().map_or_else(|| failed.clone(), |others| format!("{others}, and {failed}")).into())
}

fn borrowed(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Whether to show `line` of a run of the scenarios that passed: of its thousands, how many it had and how long it took.
fn tells(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with(HOW_MANY) || line.starts_with("Summary [")
}

fn scenarios_filter() -> String {
    format!("(package(={SCENARIOS_CRATE}) and test(={SCENARIOS_TEST}))")
}

/// `cargo`'s arguments for the part's share of every test but the scenarios.
fn others(selected: &[String], part: Part, skip: &[&str]) -> Vec<String> {
    let filter = [Some(format!("not {}", scenarios_filter())), leaving_out(skip)];
    let filter = filter.into_iter().flatten().collect::<Vec<_>>().join(" and ");
    let partition = format!("hash:{part}");
    // One test fewer at a time than there are processors: the scenarios are the other, as they were in one run.
    let args = ["--no-tests=pass", "--test-threads=-1", "--partition", &partition, "-E", &filter];
    nextest(selected, &args)
}

/// `cargo`'s arguments for the scenarios. Finding no such test fails: renamed, it would run nowhere and CI stay green.
/// Without the colours CI asks for, in which `tells` would not find its lines.
fn scenarios(selected: &[String]) -> Vec<String> {
    nextest(
        selected,
        &["--no-tests=fail", "--color=never", "--success-output", "final", "-E", &scenarios_filter()],
    )
}

fn nextest(selected: &[String], args: &[&str]) -> Vec<String> {
    // Every failing test in one run, as `rust_tests.rs` says.
    let run = ["nextest", "run", "--locked", "--status-level", "fail", "--no-fail-fast"];
    run.into_iter()
        .map(str::to_owned)
        .chain(selected.iter().cloned())
        .chain(args.iter().map(|arg| (*arg).to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter().skip_while(|arg| *arg != flag).nth(1).map(String::as_str)
    }

    /// The scenarios are left out of every part's share of the other tests, and so must be run in each part whole: by
    /// nextest's own partition they would be in one of them alone.
    #[test]
    fn the_scenarios_are_run_in_every_part_and_the_other_tests_in_one() {
        let selected = ["--workspace".to_owned()];
        for part in Part::all(2) {
            let (others, scenarios) = (others(&selected, part, &["with_runsc::"]), scenarios(&selected));
            assert_eq!(after(&others, "--partition"), Some(format!("hash:{part}").as_str()));
            let test = "(package(=weft-features) and test(=run::every_user_promise_in_specs_features_holds))";
            assert_eq!(after(&scenarios, "-E"), Some(test));
            assert_eq!(
                after(&others, "-E"),
                Some(format!("not {test} and not test(/with_runsc::/)").as_str())
            );
            assert!(!scenarios.iter().any(|arg| arg == "--partition"), "{scenarios:?}");
            assert!(scenarios.contains(&"--no-tests=fail".to_owned()), "{scenarios:?}");
            // CI sets CARGO_TERM_COLOR, and the line that says how long the scenarios took was not shown there.
            assert!(scenarios.contains(&"--color=never".to_owned()), "{scenarios:?}");
            for args in [others, scenarios] {
                assert!(
                    args.contains(&selected[0]) && args.contains(&"--no-fail-fast".to_owned()),
                    "{args:?}"
                );
            }
        }
    }

    /// What this names is there: the test, and the variable it reads.
    #[test]
    fn the_scenarios_test_has_the_name_and_reads_the_part_given_here() {
        let features = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/features/src");
        let run = std::fs::read_to_string(features.join("lib.rs")).unwrap();
        let test = SCENARIOS_TEST.trim_start_matches("run::");
        assert!(run.contains(&format!("fn {test}()")) && run.contains(&format!("var({PART_VAR:?})")));
        assert!(std::fs::read_to_string(features.join("part.rs")).unwrap().contains(HOW_MANY));
    }

    #[test]
    fn of_a_run_that_passed_it_shows_how_many_scenarios_there_were_and_how_long_they_took() {
        assert!(tells("    specs/features, part 2/2: 0 of 3 scenarios are in it"));
        assert!(tells("     Summary [  62.570s] 1 test run: 1 passed (1 slow), 22 skipped"));
        assert!(!tells("   ✔  Given a server"));
    }
}
