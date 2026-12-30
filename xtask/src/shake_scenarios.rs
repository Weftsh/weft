//! The scenarios of `weft-features` under `shake`: one test runs them all side by side, as in the usual run, and says in
//! one line which of them failed.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use super::results::{Of, end, words};
use super::{Batch, SCENARIOS, Test, USAGE, list};
use crate::Result;
use crate::scenarios::{Named, at};

const PACKAGE: &str = "weft-features";
/// How the line of a scenario that failed begins, as `crates/features/src/failed.rs` prints it.
const FAILED: &str = "scenario-failed: ";
/// What fails when a run does and no scenario of it.
pub(super) const THE_RUN: &str = "the run itself";

/// The scenarios asked for by `--scenario <file>:<line>`, given once or more: those that need a `browser`, or none.
pub(super) fn named(root: &Path, args: &[&str], browser: bool) -> Result<Vec<Named>> {
    let (pairs, rest) = args.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() || pairs.iter().any(|[flag, _]| *flag != "--scenario") {
        return Err(USAGE.into());
    }
    pairs.iter().map(|[_, place]| at(root, place, browser)).collect()
}

/// Builds the program that runs them.
pub(super) fn batch(root: &Path, scenarios: Vec<Named>) -> Result<Batch> {
    let filter = format!("package(={PACKAGE}) and test(/(^|::){SCENARIOS}$/)");
    let selected = ["-p", PACKAGE, "-E", &filter].map(str::to_owned).to_vec();
    if list(root, &selected)?.len() != 1 {
        return Err(
            format!("nextest does not list {SCENARIOS} in {PACKAGE}, which runs the scenarios").into()
        );
    }
    let places: Vec<&str> = scenarios.iter().map(|(place, _)| place.as_str()).collect();
    let env = vec![("WEFT_SCENARIO", places.join(","))];
    Ok(Batch {
        of: Of::Scenarios,
        selected,
        listed: scenarios.into_iter().collect(),
        programs: Vec::new(),
        env,
        runner: None,
        held: None,
    })
}

/// What one run says of each of its scenarios: what a failed one said, and nothing of one that passed.
pub(super) fn outcomes(event: &Value, failed: bool, listed: &BTreeSet<Test>) -> Vec<(Test, Option<String>)> {
    let said = words(event);
    let lines: Vec<(&str, &str)> =
        said.lines().filter_map(|line| line.strip_prefix(FAILED)?.split_once(' ')).collect();
    let why = |(place, name): &Test| {
        let (_, why) = lines.iter().find(|(failed, _)| failed == place)?;
        Some(why.strip_prefix(name.as_str()).unwrap_or(why).trim_start_matches(" | ").to_owned())
    };
    let mut outcomes: Vec<_> = listed.iter().map(|test| (test.clone(), why(test))).collect();
    let none_named = outcomes.iter().all(|(_, why)| why.is_none());
    outcomes.push(((PACKAGE.to_owned(), THE_RUN.to_owned()), (failed && none_named).then(|| end(&said))));
    outcomes
}

#[cfg(test)]
#[path = "shake_scenarios_tests.rs"]
mod tests;
