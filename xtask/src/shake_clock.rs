//! Each Rust test a change adds or edits, alone, with the clock 0.7 seconds later from one of its looks at it on, before
//! `shake` starts its loops. A thread that is held up between two looks meets just that, and a test that holds code to a
//! shorter limit is then red. The loops hardly ever hold one up there: the moment is some microseconds wide.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::in_scripts::One;
use super::results::end;
use super::selection::Program;
use super::{folder, function, plural, together};
use crate::Result;

/// What stands between the test program and libc's clock.
const LIBRARY: &str = include_str!("shake_clock.c");
/// More than the limits this is for, and less than the two seconds that sound code gives another server.
const LATER: Duration = Duration::from_millis(700);
/// The looks it is tried at, counted from 0. That is the test harness's own, and later from look 1 on, all a test sees is
/// as late. The farthest of the mistakes this is for was red at 14 alone (#2253); six more looks take half the time again,
/// and reach the last look of one more test of the agent's in 166.
const LOOKS: RangeInclusive<usize> = 2..=14;
/// For all tests together. The job `shake` may take this much longer for them.
const LIMIT: Duration = Duration::from_secs(30);

const NOT_HERE: &str = "left out: each test with the clock 0.7 seconds later from one of its looks at it on. That needs \
                        Linux; CI does it";
const ADVICE: &str = "A thread that is held up between two looks at the clock finds it later in just this way, on any \
                      machine that is busy: the limit these tests hold code to is then over. Hold the clock \
                      (`#[tokio::test(start_paused = true)]`, `ManualClock`), or give the code a function that says \
                      whether to go on, as `made_while` in `crates/os/src/pasta.rs` has. A wider limit is no fix.";

/// What came of one test at one look.
#[derive(Debug, PartialEq, Eq)]
enum How {
    /// It passed, or fails for something else, which the runs beside the loops tell.
    Sound,
    /// It failed each time, and never without the jump: what it said the first time.
    Red(String),
    /// The time was over before it came to its end.
    Untried,
    /// It failed, and the time was over before it was known whether it always does.
    Once,
}

/// Runs each test of `programs` so. What to tell of them, and whether none is red; nothing when there is none.
pub(super) fn all(
    root: &Path,
    programs: &[Program],
    env: &[(&'static str, String)],
) -> Result<Option<(String, bool)>> {
    if programs.is_empty() {
        return Ok(None);
    }
    if !cfg!(target_os = "linux") {
        return Ok(Some((NOT_HERE.to_owned(), true)));
    }
    within(root, programs, env, LATER, LIMIT).map(Some)
}

fn within(
    root: &Path,
    programs: &[Program],
    env: &[(&'static str, String)],
    later: Duration,
    limit: Duration,
) -> Result<(String, bool)> {
    let dir = folder()?;
    let library = built(&dir, LIBRARY)?;
    let tests: Vec<(&Program, &str)> = programs
        .iter()
        .flat_map(|program| program.tests.iter().map(move |test| (program, test.as_str())))
        .collect();
    let count = plural(tests.len(), "test");
    let what = format!(
        "{count}, each alone with the clock {} seconds later from one look at it on, at looks {} to {}",
        later.as_secs_f32(),
        LOOKS.start(),
        LOOKS.end()
    );
    println!("{what}: {} seconds at most", limit.as_secs_f32());
    let started = Instant::now();
    let run = |(program, test): (&Program, &str), at: Option<usize>| {
        let mut env = env.to_vec();
        // The harness looks at the clock beside a test that has a thread of its own, and no two runs were the same.
        env.push(("RUST_TEST_THREADS", "1".to_owned()));
        if let Some(at) = at {
            env.push(("LD_PRELOAD", library.display().to_string()));
            env.push(("JUMP_AT", at.to_string()));
            env.push(("JUMP_MS", later.as_millis().to_string()));
        }
        let one = together::start(root, program, &[test], &env, limit.saturating_sub(started.elapsed()))?;
        if one.said.contains("from LD_PRELOAD cannot be preloaded") {
            return Err(format!("the clock stayed as it is: {}", end(&one.said)).into());
        }
        Ok(one)
    };
    let turns = Mutex::new(vec![Turns::default(); tests.len()]);
    let some = || {
        let mut came = Vec::new();
        loop {
            let began = Instant::now();
            let next = next(&mut turns.lock().unwrap_or_else(PoisonError::into_inner), began);
            let Some((which, look)) = next else { return Ok(came) };
            let test = *tests.get(which).ok_or("a turn of no test")?;
            let over = started.elapsed() >= limit;
            let how = if over { How::Untried } else { tried(&|at| run(test, at), look)? };
            came.push(((test.0.package.as_str(), test.1), look, how));
            if let Some(turns) = turns.lock().unwrap_or_else(PoisonError::into_inner).get_mut(which) {
                turns.ended(began);
            }
        }
    };
    let threads = std::thread::available_parallelism()?.get();
    let came = std::thread::scope(|scope| {
        let side = || some().map_err(|error: Box<dyn std::error::Error>| error.to_string());
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(side)).collect();
        let ended = running.into_iter().map(|one| one.join().unwrap_or_else(|_| Err("it broke off".into())));
        ended.collect::<std::result::Result<Vec<_>, String>>()
    });
    let came = came.map_err(|why| format!("the tests did not run with the clock later: {why}"))?;
    Ok(judge(&what, limit, came.into_iter().flatten().collect()))
}

/// What one test had of its turns, one for each of `LOOKS`.
#[derive(Debug, Default, Clone)]
struct Turns {
    begun: usize,
    /// How long those that ended took, together.
    took: Duration,
    /// When each that has not ended began.
    running: Vec<Instant>,
}

impl Turns {
    fn ended(&mut self, began: Instant) {
        if let Some(at) = self.running.iter().position(|one| *one == began) {
            self.running.swap_remove(at);
        }
        self.took += began.elapsed();
    }

    fn taken(&self, now: Instant) -> Duration {
        self.took + self.running.iter().map(|began| now.saturating_duration_since(*began)).sum::<Duration>()
    }
}

/// Which test has the turn that begins `now`, and at which look: the one that took the least time so far, so that a slow
/// one leaves the quick ones all of theirs.
fn next(turns: &mut [Turns], now: Instant) -> Option<(usize, usize)> {
    let left = turns.iter_mut().enumerate().filter(|(_, turns)| turns.begun < LOOKS.count());
    let (which, turns) = left.min_by_key(|(_, turns)| (turns.taken(now), turns.begun))?;
    turns.running.push(now);
    turns.begun += 1;
    Some((which, LOOKS.start() + turns.begun - 1))
}

/// The library of this `source`, made in `dir`.
fn built(dir: &Path, source: &str) -> Result<PathBuf> {
    let (file, library) = (dir.join("clock.c"), dir.join("clock.so"));
    std::fs::write(&file, source)?;
    let mut cc = Command::new("cc");
    cc.args(["-O2", "-shared", "-fPIC", "-o"]).arg(&library).arg(&file);
    let made =
        cc.output().map_err(|error| format!("`cc`, which Rust links with, does not start: {error}"))?;
    if !made.status.success() {
        let said = String::from_utf8_lossy(&made.stderr);
        return Err(format!("`cc` did not build what moves the clock:\n{}", end(&said)).into());
    }
    Ok(library)
}

/// What comes of a test at this `look`: `run` runs it once, with the jump at a look or with none. One that fails is run
/// twice without, then three more times with it.
fn tried(run: &dyn Fn(Option<usize>) -> Result<One>, look: usize) -> Result<How> {
    let first = run(Some(look))?;
    if first.stopped.is_some() {
        return Ok(How::Untried);
    }
    if !first.failed {
        return Ok(How::Sound);
    }
    for at in [None, None, Some(look), Some(look), Some(look)] {
        let again = run(at)?;
        if again.stopped.is_some() {
            return Ok(How::Once);
        }
        if again.failed != at.is_some() {
            return Ok(How::Sound);
        }
    }
    Ok(How::Red(first.said))
}

/// A test's package and its name with the path of its module.
type Name<'a> = (&'a str, &'a str);

/// What to tell of all that `came` of the tests, each at its look, and whether none is red.
fn judge(what: &str, limit: Duration, mut came: Vec<(Name, usize, How)>) -> (String, bool) {
    came.sort_by_key(|(test, look, _)| (*test, *look));
    let mut red: BTreeMap<Name, (Vec<usize>, String)> = BTreeMap::new();
    let (mut untried, mut once) = (BTreeMap::new(), BTreeMap::new());
    for (test, look, how) in came {
        match how {
            How::Sound => {}
            How::Red(said) => red.entry(test).or_insert_with(|| (Vec::new(), said)).0.push(look),
            How::Untried => untried.entry(test).or_insert_with(Vec::new).push(look),
            How::Once => once.entry(test).or_insert_with(Vec::new).push(look),
        }
    }
    let mut said = what.to_owned();
    for ((package, name), (looks, words)) in &red {
        said += &format!(
            "\n\n{package} {name} failed all 4 times that the clock was later from look {} on, and neither time that it \
             was not. The first time it said:\n{}",
            listed(looks),
            end(together::words(words, name))
        );
    }
    if red.is_empty() {
        said += "\nnone failed for it";
    } else {
        let again = red.keys().map(|(_, name)| format!("\n  cargo xtask shake --test {}", function(name)));
        said += &format!("\n\n{ADVICE}\n\nTo run them so again:{}", again.collect::<String>());
    }
    for (tests, why) in [
        (once, "failed once, and it is not known whether they always do"),
        (untried, "not tried, or stopped before their end"),
    ] {
        if !tests.is_empty() {
            said += &format!("\n\n{why}, as the {} seconds were over:", limit.as_secs_f32());
        }
        for (looks, tests) in alike(tests) {
            said += &format!("\n  look {}: {tests}", listed(&looks));
        }
    }
    (said, red.is_empty())
}

/// The names of those with the same looks, together.
fn alike(tests: BTreeMap<Name, Vec<usize>>) -> BTreeMap<Vec<usize>, String> {
    let mut alike: BTreeMap<Vec<usize>, String> = BTreeMap::new();
    for ((package, name), looks) in tests {
        let names = alike.entry(looks).or_default();
        *names += &format!("{}{package} {name}", if names.is_empty() { "" } else { ", " });
    }
    alike
}

/// `3, 5 to 14`: they are in order.
fn listed(looks: &[usize]) -> String {
    let runs = looks.chunk_by(|one, next| one + 1 == *next).filter_map(|run| run.first().zip(run.last()));
    let said = runs.map(|(first, last)| match last - first {
        0 => first.to_string(),
        _ => format!("{first} to {last}"),
    });
    said.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[path = "shake_clock_tests.rs"]
mod tests;
