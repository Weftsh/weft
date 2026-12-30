//! Each Rust test a change adds or edits, once, while `strace` holds up the first `rename` and the first `accept4` of
//! each of its threads, before `shake` starts its loops. A busy machine stops one thread between two steps now and then,
//! and a test that counts on another thread to be done by some time is then red. The loops slow all threads alike, and
//! three such tests had passed beside them (#2178, #2253).

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use super::results::{Ended, Of, end, tenths};
use super::{Batch, Test, folder, function, plural, selection, shake};
use crate::gates::has_tool;
use crate::{Result, containers};

/// With 0.4 seconds one of the three passes, which has half a second of room; with 1 a sound test of the agent was red.
const HELD: Duration = Duration::from_millis(700);
/// For all tests together. The job `shake` may take this much longer for them.
const LIMIT: Duration = Duration::from_secs(60);
/// How many run at once for each processor: held up, they leave it to others.
const AT_ONCE: usize = 6;
/// How often one that failed so runs again by itself: of 10,092 tests, one failed for the others beside it alone.
const ALONE: usize = 3;

const NO_STRACE: &str = "each test with its threads held up at a `rename` and an `accept4`: that needs Linux and a \
                         `strace` that may trace, and here is none";
const ADVICE: &str = "Any machine that is busy holds up a thread like this, and what these tests waited for was then not \
                      there yet. Wait for the thing the test needs itself (a channel, a join, a line), let the stand-in \
                      answer inside the wait, or hold the clock (`#[tokio::test(start_paused = true)]`, `ManualClock`). \
                      A wider limit is no fix.";

/// Runs the tests of `batch` so. What to tell of them, and whether none is red; nothing for what is no Rust test, or
/// runs as root in containers.
pub(super) fn all(root: &Path, batch: &Batch) -> Result<Option<(String, bool)>> {
    if batch.of != Of::Tests || batch.held.is_some() {
        return Ok(None);
    }
    within(root, batch, "strace", std::env::var_os("CI").is_some(), LIMIT).map(Some)
}

fn within(root: &Path, batch: &Batch, strace: &str, in_ci: bool, limit: Duration) -> Result<(String, bool)> {
    let dir = folder()?;
    let runner = dir.join("held-up.sh");
    std::fs::write(&runner, script(strace))?;
    let runner = runner.to_str().ok_or("the temporary folder's path is no text")?;
    // As a test is started, so that one that may not trace, or is too old for this, is known before any test is red.
    if !has_tool("sh", &[runner, "true", "--exact"]) {
        let said = if in_ci { "not run, and in CI it has to" } else { "left out; CI does it" };
        return Ok((format!("{said}: {NO_STRACE}"), !in_ci));
    }
    let what = format!(
        "{}, each once with the first `rename` and the first `accept4` of each thread held up for {} seconds",
        plural(batch.listed.len(), "test"),
        HELD.as_secs_f32()
    );
    println!("{what}: {} seconds at most", limit.as_secs_f32());
    let runner = (containers::runner_variable()?, format!("sh {runner}"));
    let started = Instant::now();
    let run =
        |selected: Vec<String>, listed: BTreeSet<Test>, at_once: usize, runs: usize, limit: Duration| {
            let mut env = batch.env.clone();
            env.push(("NEXTEST_TEST_THREADS", at_once.to_string()));
            let mut held_up =
                Batch { env, runner: Some(runner.clone()), ..Batch::of_tests(selected, listed, Vec::new()) };
            shake(root, &mut held_up, runs, limit, limit)
        };
    let at_once = AT_ONCE * std::thread::available_parallelism()?.get();
    // The last quarter is for those that fail.
    let together = run(batch.selected.clone(), batch.listed.clone(), at_once, 1, limit * 3 / 4)?;
    let failed = failed(&together, &batch.listed);
    let alone = if failed.is_empty() {
        None
    } else {
        let selected = selection(&Vec::from_iter(failed.iter().cloned()));
        Some(run(selected, failed, 1, ALONE, limit.saturating_sub(started.elapsed()))?)
    };
    Ok(judge(&what, &batch.listed, &together, alone.as_ref()))
}

fn failed(ended: &Ended, listed: &BTreeSet<Test>) -> BTreeSet<Test> {
    ended.ran(listed).into_iter().filter(|(_, ran)| ran.failed > 0).map(|(test, _)| test).collect()
}

/// What nextest starts a test program through. It lists a program's tests so too: only a test's own run has `--exact`.
///
/// `rename` is held up before it is done, or the file is there already; only the first of each thread, as sound tests that
/// do many went past their nets; and strace lets go of the programs a test starts, whose time is not the test's.
fn script(strace: &str) -> String {
    let held = HELD.as_micros();
    format!(
        "case \" $* \" in *\" --exact \"*) ;; *) exec \"$@\" ;; esac\n\
         exec {strace} -f -b execve -qq -o /dev/null -e trace=rename,accept4 \\\n  \
         -e inject=rename:delay_enter={held}:when=1 -e inject=accept4:delay_exit={held}:when=1 \"$@\"\n"
    )
}

/// What to tell of the run of all that were `listed`, `together`, and of those that failed there, `alone`; and whether
/// none is red. One that passes alone each time failed for what ran beside it, which the loops are for.
fn judge(what: &str, listed: &BTreeSet<Test>, together: &Ended, alone: Option<&Ended>) -> (String, bool) {
    let again = failed(together, listed);
    let ran = alone.map(|alone| alone.ran(&again)).unwrap_or_default();
    let red: Vec<_> = ran.iter().filter(|(_, ran)| ran.failed > 0).collect();
    let mut said = what.to_owned();
    for ((package, name), ran) in &red {
        said += &format!(
            "\n\n{package} {name} failed in {} of its {} runs alone, with no loops and no other test beside it, while one \
             of its threads was held up for {} seconds. The first time it said:\n{}",
            ran.failed,
            ran.runs,
            HELD.as_secs_f32(),
            ran.words
        );
    }
    if red.is_empty() {
        said += "\nnone failed for it";
    } else {
        let names =
            red.iter().map(|((_, name), _)| format!("\n  cargo xtask shake --test {}", function(name)));
        said += &format!("\n\n{ADVICE}\n\nTo run them so again:{}", names.collect::<String>());
    }
    let passed = ran.iter().filter(|(_, ran)| ran.failed == 0);
    let passed: String = passed.map(|((package, name), _)| format!("\n  {package} {name}")).collect();
    if !passed.is_empty() {
        said += &format!("\n\nfailed once beside others and never alone, so not red:{passed}");
    }
    let mut answered = true;
    let once = "failed once beside others, and it is not known whether they do alone";
    let runs = [(Some(together), listed, "not tried, or stopped before their end"), (alone, &again, once)];
    for (ended, of, why) in runs {
        let Some(ended) = ended else { continue };
        let ran = ended.ran(of);
        let without: Vec<&Test> = of.iter().filter(|test| !ran.contains_key(*test)).collect();
        // Never a pass for want of results: only the limit may leave a test without its run.
        if let Some(spent) = ended.stopped {
            let names =
                without.iter().map(|(package, name)| format!("\n  {package} {name}")).collect::<String>();
            if !names.is_empty() {
                said += &format!("\n\n{why}, as the time was over after {} seconds:{names}", tenths(spent));
            }
        } else if !without.is_empty() || (!ended.success && failed(ended, of).is_empty()) {
            answered = false;
            let last = end(&ended.log);
            said += &format!("\n\nnextest ended with no answer for every test: its last lines were\n{last}");
        }
    }
    (said, answered && red.is_empty())
}

#[cfg(test)]
#[path = "shake_held_up_tests.rs"]
mod tests;
