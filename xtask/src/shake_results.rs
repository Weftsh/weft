//! What nextest left of a shake, read: how often each test came to its end, which failed, and what is said of it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::Value;

use super::in_scenarios::{self, THE_RUN};
use super::{RUNS, Test, function, plural};
use crate::metadata::field;

/// Fewer runs than this say little: #473's test failed in every second one.
const ENOUGH: usize = 5;
/// How many of the last lines that a failed test, or nextest, said are shown.
const WORDS: usize = 40;

/// What a run is of, as its report names it: `Test` is a scenario's place and name for scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Tests,
    /// Tests that make containers, `--containers`.
    Containers,
    Scenarios,
    /// Scenarios that need a browser, `--dashboard`.
    Dashboard,
    /// Tests of scripts under `tools/`, `--script`: each is known by its file alone.
    Scripts,
}

impl Of {
    pub(super) fn count(self, of: usize) -> String {
        let one = match self {
            Self::Tests | Self::Containers => "test",
            Self::Scenarios | Self::Dashboard => "scenario",
            Self::Scripts => "file",
        };
        plural(of, one)
    }

    fn name(self, (package, name): &Test) -> String {
        if self == Self::Scripts { package.clone() } else { format!("{package} {name}") }
    }

    /// The arguments that run `failed` again: a run that failed by itself, with all it was of.
    fn again(self, failed: &Test, listed: &BTreeSet<Test>) -> String {
        match self {
            Self::Tests | Self::Containers => format!(" --test {}", function(&failed.1)),
            Self::Scenarios if failed.1 == THE_RUN => {
                listed.iter().map(|(place, _)| format!(" --scenario {place}")).collect()
            }
            Self::Scenarios => format!(" --scenario {}", failed.0),
            Self::Dashboard => format!(" --dashboard --scenario {}", failed.0),
            Self::Scripts => format!(" --script {}", failed.0),
        }
    }

    /// Whether enough came to its end for a stop at the limit, by the JSON nextest has written so far, whose last line
    /// may be half a one: any of them, and of the tests that make containers each.
    pub(super) fn tried(self, json: &str, listed: &BTreeSet<Test>) -> bool {
        let events = json.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
        let mut ended = events.filter(|event| failed(event).is_some());
        if self != Self::Containers {
            return ended.next().is_some();
        }
        let ended: BTreeSet<Test> = ended.filter_map(|event| Some(run_of(&event)?.1)).collect();
        listed.is_subset(&ended)
    }

    const fn advice(self) -> &'static str {
        match self {
            Self::Dashboard => {
                "Wait for what the page itself says, not for a time, and look for what is there once alone."
            }
            Self::Scripts => {
                "Wait for what the script itself says, not for a time, or hold the clock in the test (`date` and \
                 `sleep` of its own first in `PATH`; in node, `Date.now` and mocked timers)."
            }
            Self::Tests | Self::Containers | Self::Scenarios => {
                "Wait for what the code itself says, not for a time, or hold the clock in the test (`ManualClock`)."
            }
        }
    }
}

/// What nextest left: one line of JSON a run, its log, and how it ended.
pub(super) struct Ended {
    pub(super) of: Of,
    pub(super) json: String,
    pub(super) log: String,
    /// After how long it was stopped here, if it was.
    pub(super) stopped: Option<Duration>,
    pub(super) success: bool,
}

/// The runs of one test that came to their end.
#[derive(Debug, Default)]
pub(super) struct Ran {
    pub(super) runs: usize,
    pub(super) failed: usize,
    /// What the first failure said.
    pub(super) words: String,
}

/// How often each came to its end, and how all of them did together.
pub(super) struct Runs<'a> {
    pub(super) of: Of,
    pub(super) ran: BTreeMap<Test, Ran>,
    /// What ran them.
    pub(super) runner: &'static str,
    /// What that said last, for when there is no answer.
    pub(super) log: &'a str,
    /// After how long it was stopped here, if it was.
    pub(super) stopped: Option<Duration>,
    pub(super) success: bool,
}

impl Ended {
    /// What to tell of the tests that were to run, and whether that is a pass.
    pub(super) fn judge(&self, listed: &BTreeSet<Test>) -> (String, bool) {
        let (of, ran, log) = (self.of, self.ran(listed), &self.log);
        let (stopped, success) = (self.stopped, self.success);
        Runs { of, ran, runner: "nextest", log, stopped, success }.judge(listed)
    }

    pub(super) fn ran(&self, listed: &BTreeSet<Test>) -> BTreeMap<Test, Ran> {
        let cut = self.cut();
        let mut ran: BTreeMap<Test, Ran> = BTreeMap::new();
        for line in self.json.lines() {
            let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
            let Some(failed) = failed(&event) else { continue };
            let Some((run, test)) = run_of(&event) else { continue };
            if failed && run.parse().is_ok_and(|run: usize| cut.contains(&(run + 1, test.clone()))) {
                continue;
            }
            let outcomes = match self.of {
                Of::Tests | Of::Containers => vec![(test, failed.then(|| end(&words(&event))))],
                _ => in_scenarios::outcomes(&event, failed, listed),
            };
            for (test, why) in outcomes {
                let ran = ran.entry(test).or_default();
                ran.runs += 1;
                let Some(why) = why else { continue };
                ran.failed += 1;
                if ran.failed == 1 {
                    ran.words = why;
                }
            }
        }
        ran
    }

    /// The runs that ended after nextest was stopped here, which the JSON calls failed as it does the others. It prints
    /// a test only when all of its program's have ended, so only the log says which came first.
    fn cut(&self) -> BTreeSet<(usize, Test)> {
        if self.stopped.is_none() {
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

impl Runs<'_> {
    /// What to tell of those that were to run, and whether that is a pass.
    pub(super) fn judge(&self, listed: &BTreeSet<Test>) -> (String, bool) {
        let ran = &self.ran;
        let runs = |test: &Test| ran.get(test).map_or(0, |ran| ran.runs);
        let (fewest, most) =
            (listed.iter().map(runs).min().unwrap_or(0), listed.iter().map(runs).max().unwrap_or(0));
        let failed: Vec<(&Test, &Ran)> = ran.iter().filter(|(_, ran)| ran.failed > 0).collect();
        // Never a pass for want of results: only the limit may leave a test with fewer runs than it was to have.
        if failed.is_empty() && self.stopped.is_none() && (!self.success || fewest < RUNS) {
            let (end, runner) = (end(self.log), self.runner);
            return (
                format!("{end}\n{runner} ended with no answer for every test: its last lines are above"),
                false,
            );
        }
        let often = if fewest == most { format!("{most}") } else { format!("{fewest} to {most}") };
        let mut said = format!(
            "{} ran, {often} times each",
            self.of.count(listed.iter().filter(|t| runs(t) > 0).count())
        );
        if let Some(spent) = self.stopped {
            said += &format!("; stopped at {} seconds", tenths(spent));
        }
        if most > 0 && fewest < ENOUGH {
            let more = match self.of {
                Of::Tests | Of::Containers => "run the ones that matter alone, with --test",
                Of::Scenarios => "run the ones that matter alone, with --scenario",
                Of::Dashboard => "run the ones that matter alone, with --dashboard --scenario",
                Of::Scripts => "run it again for more",
            };
            said += &format!("\nfewer than {ENOUGH} runs say little: {more}");
        }
        for test in listed.iter().filter(|test| runs(test) == 0) {
            let what = if self.of == Of::Scripts { "not tried, as it " } else { "" };
            said += &format!("\n{what}never got to its end: {}", self.of.name(test));
        }
        // A script's test may take longer here than any run gets, for no fault of its own.
        if most == 0 && failed.is_empty() && self.of == Of::Scripts {
            return (said, true);
        }
        if most == 0 && failed.is_empty() {
            said += "\nno run came to its end, so none of them was tried: take a part of them by itself, in a change of \
                     its own, or make the slowest quicker";
            return (said, false);
        }
        // A few tests of the change itself: one that hangs is not passed for the others that ended.
        if fewest == 0 && failed.is_empty() && self.of == Of::Containers {
            said += "\nnot every test had a run that came to its end, and one that was not tried has not passed: it \
                     waits for what a busy machine never does, or all of them are too slow together, and then take a \
                     part of them by itself, in a change of its own";
            return (said, false);
        }
        if failed.is_empty() {
            return (said + "\nnone failed", true);
        }
        for (test, ran) in &failed {
            let what = if test.1 == THE_RUN {
                "no scenario failed, but at its end the run itself".to_owned()
            } else {
                self.of.name(test)
            };
            said += &format!("\n\n{what} failed in {} of its {} runs", ran.failed, ran.runs);
            said += &format!(". The first time it said:\n{}", ran.words);
        }
        said += &format!("\n\n{}", self.of.advice());
        said += " A wider limit is not a fix. To run one again:";
        for (test, _) in &failed {
            said += &format!("\n  cargo xtask shake{}", self.of.again(test, listed));
        }
        (said, false)
    }
}

/// Whether a test failed, where the event is the end of one.
fn failed(event: &Value) -> Option<bool> {
    match (field(event, "type").as_str(), field(event, "event").as_str()) {
        (Some("test"), Some("ok")) => Some(false),
        (Some("test"), Some("failed")) => Some(true),
        _ => None,
    }
}

/// Which run of which test an event is of: `weft-router::bin/weft-router@stress-3$serve::tests::the_name`, counted from 0.
fn run_of(event: &Value) -> Option<(&str, Test)> {
    let (from, name) = field(event, "name").as_str()?.split_once('$')?;
    let (binary, run) = from.split_once("@stress-")?;
    Some((run, (package_of(binary), name.to_owned())))
}

/// What a failed test printed.
pub(super) fn words(event: &Value) -> String {
    match field(event, "stdout") {
        Value::String(said) if !said.trim().is_empty() => said.trim().to_owned(),
        _ => "nothing: its program ended without a word".to_owned(),
    }
}

/// Seconds with one digit after the point, and none for a whole number.
pub(super) fn tenths(spent: Duration) -> f64 {
    (spent.as_secs_f64() * 10.0).round() / 10.0
}

/// The last lines of a text, where a panic is.
pub(super) fn end(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines.get(lines.len().saturating_sub(WORDS)..).unwrap_or_default().join("\n")
}

/// The package in nextest's name of a program of tests: `weft-router::bin/weft-router`.
fn package_of(binary: &str) -> String {
    binary.split("::").next().unwrap_or(binary).to_owned()
}
