//! Each Rust test a change adds or edits, once, while `strace` holds up the first `rename` and the first `accept4` of
//! each of its threads, before `shake` starts its loops. A busy machine stops one thread between two steps now and then,
//! and a test that counts on another thread to be done by some time is then red. The loops slow all threads alike, and
//! three such tests had passed beside them (#2178, #2253).

use std::collections::{BTreeMap, BTreeSet};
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
/// How often one that failed so runs again by itself, as of 10,092 tests one failed only for the others beside it; and
/// then with nothing held up, as `sudo` never works under the `strace` of who is not root.
const ALONE: usize = 3;

/// Every way to rename, each with a `?`, as `strace` refuses a name its architecture lacks: arm64 has no `rename`.
const RENAMES: &str = "?rename,?renameat,?renameat2";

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
    let (held_up, traced) = (dir.join("held-up.sh"), dir.join("traced.sh"));
    std::fs::write(&held_up, script(strace, Some(HELD)))?;
    std::fs::write(&traced, script(strace, None))?;
    // As a test is started, so that one that may not trace, or is too old for this, is known before any test is red.
    if !has_tool("sh", &[&held_up.to_string_lossy(), "true", "--exact"]) {
        let said = if in_ci { "not run, and in CI it has to" } else { "left out; CI does it" };
        return Ok((format!("{said}: {NO_STRACE}"), !in_ci));
    }
    let what = format!(
        "{}, each once with the first `rename` and the first `accept4` of each thread held up for {} seconds",
        plural(batch.listed.len(), "test"),
        HELD.as_secs_f32()
    );
    println!("{what}: {} seconds at most", limit.as_secs_f32());
    let (variable, started) = (containers::runner_variable()?, Instant::now());
    let run =
        |by: &Path, selected: Vec<String>, listed: &BTreeSet<Test>, (at_once, runs), limit: Duration| {
            let mut env = batch.env.clone();
            env.push(("NEXTEST_TEST_THREADS", usize::to_string(&at_once)));
            let runner = Some((variable.clone(), format!("sh {}", by.display())));
            let mut batch = Batch { env, runner, ..Batch::of_tests(selected, listed.clone(), Vec::new()) };
            shake(root, &mut batch, runs, limit, limit)
        };
    let at_once = AT_ONCE * std::thread::available_parallelism()?.get();
    // The last quarter is for those that fail.
    let together = run(&held_up, batch.selected.clone(), &batch.listed, (at_once, 1), limit * 3 / 4)?;
    let mut left = failed(&together, &batch.listed);
    let mut runs = vec![together];
    for by in [&held_up, &traced] {
        if !left.is_empty() {
            let selected = selection(&Vec::from_iter(left.iter().cloned()));
            let ended = run(by, selected, &left, (1, ALONE), limit.saturating_sub(started.elapsed()))?;
            left = failed(&ended, &left);
            runs.push(ended);
        }
    }
    Ok(judge(&what, &batch.listed, &runs))
}

fn failed(ended: &Ended, listed: &BTreeSet<Test>) -> BTreeSet<Test> {
    ended.ran(listed).into_iter().filter(|(_, ran)| ran.failed > 0).map(|(test, _)| test).collect()
}

/// What nextest starts a test program through. It lists a program's tests so too: only a test's own run has `--exact`.
///
/// `rename` is held up before it is done, or the file is there already; only the first of each thread, as sound tests that
/// do many went past their nets; and strace lets go of the programs a test starts, whose time is not the test's.
fn script(strace: &str, held: Option<Duration>) -> String {
    let inject = held.map(|held| held.as_micros()).map_or(String::new(), |held| {
        format!("-e 'inject={RENAMES}:delay_enter={held}:when=1' -e inject=accept4:delay_exit={held}:when=1 ")
    });
    format!(
        "case \" $* \" in *\" --exact \"*) ;; *) exec \"$@\" ;; esac\n\
         exec {strace} -f -b execve -qq -o /dev/null -e 'trace={RENAMES},accept4' {inject}\"$@\"\n"
    )
}

/// What to tell of the `runs`, and whether none is red: the first is of all that were `listed`, the second of those that
/// failed in it, alone, and the third of those that failed again, with nothing held up. Red is what fails alone and not
/// each time there; the others the loops judge.
fn judge(what: &str, listed: &BTreeSet<Test>, runs: &[Ended]) -> (String, bool) {
    let whys = [
        "not tried, or stopped before their end",
        "failed once beside others, and it is not known whether they do alone",
        "failed alone, and it is not known whether they do with nothing held up",
    ];
    let (mut of, mut notes, mut answered) = (listed.clone(), String::new(), true);
    let (mut alone, mut red) = (BTreeMap::new(), Vec::new());
    for (at, (ended, why)) in runs.iter().zip(whys).enumerate() {
        let ran = ended.ran(&of);
        let failed = failed(ended, &of);
        let named = |tests: Vec<&Test>, why: &str| {
            let names = tests.iter().map(|(package, name)| format!("\n  {package} {name}"));
            if tests.is_empty() { String::new() } else { format!("\n\n{why}:{}", names.collect::<String>()) }
        };
        let without: Vec<&Test> = of.iter().filter(|test| !ran.contains_key(*test)).collect();
        // Never a pass for want of results: only the limit may leave a test without its run.
        if let Some(spent) = ended.stopped {
            notes += &named(without, &format!("{why}, as the time was over after {} seconds", tenths(spent)));
        } else if !without.is_empty() || (!ended.success && failed.is_empty()) {
            answered = false;
            let last = end(&ended.log);
            notes += &format!("\n\nnextest ended with no answer for every test: its last lines were\n{last}");
        }
        if at == 1 {
            let passed = ran.iter().filter(|(_, ran)| ran.failed == 0).map(|(test, _)| test).collect();
            notes += &named(passed, "failed once beside others and never alone, so not red");
            alone = ran;
        } else if at == 2 {
            let (always, not): (Vec<_>, Vec<_>) = ran.iter().partition(|(_, ran)| ran.failed == ran.runs);
            let always = always.into_iter().map(|(test, _)| test).collect();
            notes += &named(
                always,
                "failed each time with nothing held up too, so not tried: a test does under `strace` \
                                     that needs `sudo`, and one that always does is red beside the loops",
            );
            red = not.into_iter().map(|(test, _)| test.clone()).collect();
        }
        of = failed;
    }
    let mut said = what.to_owned();
    for (test, ran) in alone.iter().filter(|(test, _)| red.contains(test)) {
        said += &format!(
            "\n\n{} {} failed in {} of its {} runs alone, with no loops and no other test beside it, while one of its \
             threads was held up for {} seconds. The first time it said:\n{}",
            test.0,
            test.1,
            ran.failed,
            ran.runs,
            HELD.as_secs_f32(),
            ran.words
        );
    }
    if red.is_empty() {
        said += "\nnone failed for it";
    } else {
        let names = red.iter().map(|(_, name)| format!("\n  cargo xtask shake --test {}", function(name)));
        said += &format!("\n\n{ADVICE}\n\nTo run them so again:{}", names.collect::<String>());
    }
    (said + &notes, answered && red.is_empty())
}

#[cfg(test)]
#[path = "shake_held_up_tests.rs"]
mod tests;
