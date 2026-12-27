//! The dashboard's scenarios under `shake --dashboard`: `web/dashboard/tests/again.mjs` runs them, each time on new
//! control planes and stand-ins, beside one endless loop a processor.
//!
//! Not the ten that Rust tests have: a browser, its page and two control planes want a processor as well. A scenario of
//! 3 seconds takes 8 with one loop a processor and 16 with three; with ten it would be over its time for no fault of
//! its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::results::{Of, Ran, Runs};
use super::{RUNS, Test, USAGE, in_scenarios, plural};
use crate::Result;
use crate::dashboard;
use crate::gates::command;
use crate::metadata::field;
use crate::scenarios::to_run;
use crate::shake_loops::{self, Loops};

const LOOPS_A_PROCESSOR: usize = 1;
/// For all the runs together, after the builds.
const LIMIT: Duration = Duration::from_secs(180);
/// What `again.mjs` ends with when somebody stopped it and nothing had failed.
const INTERRUPTED: i32 = 130;

/// Runs the scenarios `args` ask for beside the loops, each of which is `program`.
pub(super) fn run(root: &Path, program: &Path, args: &[&str]) -> Result {
    let scenarios = match args {
        [] => to_run(root, "origin/main")?.1,
        ["--base", base] => to_run(root, base)?.1,
        ["--test", ..] => return Err(USAGE.into()),
        _ => in_scenarios::named(root, args, true)?,
    };
    if scenarios.is_empty() {
        println!("the change adds or edits no scenario of the dashboard, nor a step that one uses");
        return Ok(());
    }
    let chrome = dashboard::tools().map_err(|tool| format!("not installed, and needed: {tool}"))?;
    let env = dashboard::env(&chrome, "1/1");
    dashboard::build(root, &env)?;

    let listed: BTreeSet<Test> = scenarios.into_iter().collect();
    // In `target`, and not in a temporary folder: Ctrl-C ends this program at once, and nothing would take it away.
    let answer = root.join("target/shake-dashboard.json");
    if answer.exists() {
        std::fs::remove_file(&answer)?;
    }
    let (runs, seconds) = (RUNS.to_string(), LIMIT.as_secs().to_string());
    let answer_path = answer.to_string_lossy();
    let mut again = vec!["tests/again.mjs", "--runs", &runs, "--seconds", &seconds, "--json", &answer_path];
    again.extend(listed.iter().map(|(place, _)| place.as_str()));

    let count = LOOPS_A_PROCESSOR * std::thread::available_parallelism()?.get();
    println!(
        "{}: {RUNS} runs of each, or as many as fit in {seconds} seconds, beside {}",
        Of::Dashboard.count(listed.len()),
        plural(count, "loop")
    );
    let loops = Loops::start(count, program, &[shake_loops::COMMAND])?;
    let started = Instant::now();
    // In this program's own group, so that Ctrl-C reaches it as well: it then ends what it started.
    let status = command(&root.join("web/dashboard"), "node", &again, &env)?.status()?;
    let spent = started.elapsed();
    drop(loops);
    if status.code() == Some(INTERRUPTED) {
        return Err("the runs were interrupted".into());
    }
    let answer = std::fs::read_to_string(&answer)
        .map_err(|_| format!("again.mjs ended with {status} and no answer: what it said is above"))?;
    let (said, passed) = judge(&serde_json::from_str(&answer)?, spent, &listed);
    println!("\n{said}");
    if passed {
        Ok(())
    } else {
        Err("the scenarios do not hold on a busy machine, or did not run: see above".into())
    }
}

/// What to tell of `answer`, which `again.mjs` wrote after `spent`, and whether that is a pass.
pub(super) fn judge(answer: &Value, spent: Duration, listed: &BTreeSet<Test>) -> (String, bool) {
    let trouble = field(answer, "trouble").as_str();
    let stopped = field(answer, "stopped").is_string().then_some(spent);
    let ran = ran(answer, listed);
    let any_failed = ran.values().any(|ran| ran.failed > 0);
    let runs = Runs {
        of: Of::Dashboard,
        ran,
        runner: "again.mjs",
        log: trouble.unwrap_or_default(),
        stopped,
        success: trouble.is_none(),
    };
    let (mut said, passed) = runs.judge(listed);
    if let Some(trouble) = trouble.filter(|_| any_failed) {
        said += &format!("\n\nThe last run ended without its result:\n{trouble}");
    }
    (said, passed && trouble.is_none())
}

/// How often each came to its end. One is known by its place: `again.mjs` names a row of `Examples` in its own way.
fn ran(answer: &Value, listed: &BTreeSet<Test>) -> BTreeMap<Test, Ran> {
    // One with no number has no run, and so never passes.
    let number = |one: &Value, name| usize::try_from(field(one, name).as_u64()?).ok();
    let scenarios = field(answer, "scenarios").as_array().into_iter().flatten();
    scenarios
        .filter_map(|one| {
            let place = format!("{}:{}", field(one, "file").as_str()?, field(one, "line").as_u64()?);
            let test = listed.iter().find(|(listed, _)| *listed == place)?;
            let words = field(one, "first").as_str().map_or_else(String::new, str::to_owned);
            Some((test.clone(), Ran { runs: number(one, "runs")?, failed: number(one, "failed")?, words }))
        })
        .collect()
}

#[cfg(test)]
#[path = "shake_dashboard_tests.rs"]
mod tests;
