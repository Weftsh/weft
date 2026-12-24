//! What nextest left of a shake, read: how often each test came to its end, which failed, and what is said of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{LIMIT, RUNS, Test, count, function};
use crate::metadata::field;

/// Fewer runs than this say little: #473's test failed in every second one.
const ENOUGH: usize = 5;
/// How many of the last lines that a failed test, or nextest, said are shown.
const WORDS: usize = 40;

/// What nextest left: one line of JSON a run, its log, and how it ended.
pub(super) struct Ended {
    pub(super) json: String,
    pub(super) log: String,
    /// Whether it was stopped here, at the limit.
    pub(super) stopped: bool,
    pub(super) success: bool,
}

/// The runs of one test that came to their end.
#[derive(Debug, Default)]
pub(super) struct Ran {
    pub(super) runs: usize,
    pub(super) failed: usize,
    /// What the first failure said.
    words: String,
}

impl Ended {
    /// What to tell of the tests that were to run, and whether that is a pass.
    pub(super) fn judge(&self, listed: &BTreeSet<Test>) -> (String, bool) {
        let ran = self.ran();
        let runs = |test: &Test| ran.get(test).map_or(0, |ran| ran.runs);
        let (fewest, most) =
            (listed.iter().map(runs).min().unwrap_or(0), listed.iter().map(runs).max().unwrap_or(0));
        let failed: Vec<(&Test, &Ran)> = ran.iter().filter(|(_, ran)| ran.failed > 0).collect();
        // Never a pass for want of results: only the limit may leave a test with fewer runs than it was to have.
        if failed.is_empty() && !self.stopped && (!self.success || fewest < RUNS) {
            let end = end(&self.log);
            return (
                format!("{end}\nnextest ended with no answer for every test: its last lines are above"),
                false,
            );
        }
        let often = if fewest == most { format!("{most}") } else { format!("{fewest} to {most}") };
        let mut said =
            format!("{} ran, {often} times each", count(listed.iter().filter(|test| runs(test) > 0).count()));
        if self.stopped {
            said += &format!("; stopped at {} seconds", LIMIT.as_secs());
        }
        if fewest < ENOUGH {
            said += &format!(
                "\nfewer than {ENOUGH} runs say little: run the ones that matter alone, with --test"
            );
        }
        for (package, name) in listed.iter().filter(|test| runs(test) == 0) {
            said += &format!("\nnever got to its end: {package} {name}");
        }
        if failed.is_empty() {
            return (said + "\nnone failed", true);
        }
        for ((package, name), ran) in &failed {
            said += &format!("\n\n{package} {name} failed in {} of its {} runs", ran.failed, ran.runs);
            said += &format!(". The first time it said:\n{}", ran.words);
        }
        said += "\n\nWait for what the code itself says, not for a time, or hold the clock in the test (`ManualClock`).";
        said += " A wider limit is not a fix. To run one again:";
        for ((_, name), _) in &failed {
            said += &format!("\n  cargo xtask shake --test {}", function(name));
        }
        (said, false)
    }

    pub(super) fn ran(&self) -> BTreeMap<Test, Ran> {
        let cut = self.cut();
        let mut ran: BTreeMap<Test, Ran> = BTreeMap::new();
        for line in self.json.lines() {
            let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
            let failed = match (field(&event, "type").as_str(), field(&event, "event").as_str()) {
                (Some("test"), Some("ok")) => false,
                (Some("test"), Some("failed")) => true,
                _ => continue,
            };
            // `weft-router::bin/weft-router@stress-3$serve::tests::the_name`, counted from 0.
            let name = field(&event, "name").as_str().and_then(|name| name.split_once('$'));
            let Some((from, name)) = name else { continue };
            let Some((binary, run)) = from.split_once("@stress-") else { continue };
            let test = (package_of(binary), name.to_owned());
            if failed && run.parse().is_ok_and(|run: usize| cut.contains(&(run + 1, test.clone()))) {
                continue;
            }
            let ran = ran.entry(test).or_default();
            ran.runs += 1;
            ran.failed += usize::from(failed);
            if failed && ran.failed == 1 {
                ran.words = match field(&event, "stdout") {
                    Value::String(said) if !said.trim().is_empty() => end(said.trim()),
                    _ => "nothing: its program ended without a word".to_owned(),
                };
            }
        }
        ran
    }

    /// The runs that ended after nextest was stopped here, which the JSON calls failed as it does the others. It prints
    /// a test only when all of its program's have ended, so only the log says which came first.
    fn cut(&self) -> BTreeSet<(usize, Test)> {
        if !self.stopped {
            return BTreeSet::new();
        }
        let after = self.log.lines().skip_while(|line| !line.contains("Cancelling due to signal"));
        // `SIGTERM [   2.662s] [ 2/10] (3/3) weft-router::bin/weft-router serve::tests::the_name`, counted from 1.
        after
            .filter_map(|line| {
                let run =
                    line.split(['[', ']']).find_map(|part| part.split_once('/')?.0.trim().parse().ok())?;
                let mut words = line.split_whitespace().rev();
                let name = words.next()?.to_owned();
                Some((run, (package_of(words.next()?), name)))
            })
            .collect()
    }
}

/// The last lines of a text, where a panic is.
fn end(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines.get(lines.len().saturating_sub(WORDS)..).unwrap_or_default().join("\n")
}

/// The package in nextest's name of a program of tests: `weft-router::bin/weft-router`.
fn package_of(binary: &str) -> String {
    binary.split("::").next().unwrap_or(binary).to_owned()
}
