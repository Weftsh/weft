//! The Rust tests a change adds or edits, those of one test program together in one process of it, before `shake` starts
//! its loops. nextest gives each test a process of its own, so what two of them share (a static, a folder named after
//! the process, a port) spoils them only under `cargo test`, for whoever runs that next.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use super::in_scripts::{One, once};
use super::results::{end, tenths};
use super::selection::Program;
use super::{CEILING, RUNS, folder, leftovers, plural};
use crate::gates::command;
use crate::{Result, postgres};

/// For the programs all together, but for the first run of each. The job `shake` may take this much longer for them.
const LIMIT: Duration = Duration::from_secs(10);
/// What the first run of a program leaves for that of each one after it, should it never end.
const RESERVE: Duration = Duration::from_secs(5);

/// What the runs of one program came to.
struct Tried<'a> {
    program: &'a Program,
    runs: usize,
    longest: Duration,
    /// How often each test failed that did, and what it said the first time.
    failed: BTreeMap<String, (usize, String)>,
    /// Why a run gave no answer for every test. It has no more runs then.
    broken: Option<String>,
}

/// Runs the tests of each program that has more than one. What to tell of them, and whether none failed; nothing when
/// there is no such program.
pub(super) fn all(
    root: &Path,
    programs: &[Program],
    env: &[(&'static str, String)],
) -> Result<Option<(String, bool)>> {
    within(root, programs, env, LIMIT, CEILING)
}

fn within(
    root: &Path,
    programs: &[Program],
    env: &[(&'static str, String)],
    limit: Duration,
    ceiling: Duration,
) -> Result<Option<(String, bool)>> {
    let more_than_one = programs.iter().filter(|program| program.tests.len() > 1);
    let mut all: Vec<Tried> = more_than_one.map(Tried::none).collect();
    if all.is_empty() {
        return Ok(None);
    }
    println!(
        "the tests of {}, each program's in one process: {RUNS} runs, or as many as fit in {} seconds and one at least",
        plural(all.len(), "program"),
        limit.as_secs_f32()
    );
    let started = Instant::now();
    // In turns, so that a slow program does not take the later ones' runs.
    for run in 0..RUNS {
        let programs = all.len();
        for (at, tried) in all.iter_mut().enumerate() {
            let fits = run == 0 || started.elapsed() + tried.longest <= limit;
            if fits && tried.broken.is_none() {
                let after = if run == 0 { programs - at - 1 } else { 0 };
                tried.run(root, env, may_take(ceiling, started.elapsed(), u32::try_from(after)?))?;
            }
        }
    }
    let mut said = Vec::new();
    for tried in &all {
        said.push(tried.judge(root, env, &|| ceiling.saturating_sub(started.elapsed()))?);
    }
    let passed = said.iter().all(|(_, passed)| *passed);
    Ok(Some((said.into_iter().map(|(said, _)| said).collect::<Vec<_>>().join("\n\n"), passed)))
}

/// How long a run may go on, `spent` of the `ceiling` being gone and so many programs `after` it still without a run:
/// till only their `RESERVE` is left, or for an equal share where that is more.
fn may_take(ceiling: Duration, spent: Duration, after: u32) -> Duration {
    let left = ceiling.saturating_sub(spent);
    left.saturating_sub(RESERVE.saturating_mul(after)).max(left / after.saturating_add(1))
}

impl<'a> Tried<'a> {
    const fn none(program: &'a Program) -> Self {
        Self { program, runs: 0, longest: Duration::ZERO, failed: BTreeMap::new(), broken: None }
    }

    fn run(&mut self, root: &Path, env: &[(&'static str, String)], ceiling: Duration) -> Result {
        let started = Instant::now();
        let tests: Vec<&str> = self.program.tests.iter().map(String::as_str).collect();
        let One { stopped, failed, said } = start(root, self.program, &tests, env, ceiling)?;
        self.runs += 1;
        self.longest = self.longest.max(started.elapsed());
        if let Some(spent) = stopped {
            let ended = |test: &str| {
                ["ok", "FAILED"].iter().any(|how| said.contains(&format!("test {test} ... {how}")))
            };
            let left: Vec<&str> = tests.into_iter().filter(|test| !ended(test)).collect();
            self.broken = Some(format!(
                "it was stopped after {} seconds, and these had not come to their end: {}",
                tenths(spent),
                left.join(" ")
            ));
            return Ok(());
        }
        let names = failures(&said);
        // Never a pass for want of results, as when a test ends the whole process.
        if failed == names.is_empty() || (!failed && !passed(&said, tests.len())) {
            self.broken = Some(format!("its last lines were\n{}", end(&said)));
        }
        for name in names {
            self.failed.entry(name.to_owned()).or_insert_with(|| (0, end(words(&said, name)))).0 += 1;
        }
        Ok(())
    }

    /// What to tell of the program's runs, and whether that is a pass. A test that failed is run by itself first, within
    /// what is `left` of the time: one that fails there too shares nothing, and of one that was stopped nobody knows.
    fn judge(
        &self,
        root: &Path,
        env: &[(&'static str, String)],
        left: &dyn Fn() -> Duration,
    ) -> Result<(String, bool)> {
        let Self { program, runs, failed, broken, .. } = self;
        let count = plural(program.tests.len(), "test");
        let mut said = format!("{}: {count} ran in one process, {}", program.id, plural(*runs, "time"));
        if failed.is_empty() && broken.is_none() {
            return Ok((said + "\nnone failed", true));
        }
        let (mut shares, mut by_itself, mut unknown) = (false, Vec::new(), Vec::new());
        for (name, (times, words)) in failed {
            said += &format!(
                "\n\n{} {name} failed in {times} of its {runs} runs. The first time it said:\n{words}",
                program.package
            );
            let alone = start(root, program, &[name], env, left())?;
            if alone.stopped.is_some() {
                unknown.push(name.as_str());
            } else if alone.failed {
                by_itself.push(name.as_str());
            } else {
                shares = true;
            }
        }
        if let Some(why) = broken {
            said += &format!("\n\n{} ended with no answer for every test: {why}", program.id);
        }
        if !by_itself.is_empty() {
            said +=
                &format!("\n\nNot for what they share, as these do not pass alone: {}", by_itself.join(" "));
        }
        if !unknown.is_empty() {
            said += &format!(
                "\n\nNot known whether these pass alone, as that run was stopped before its end: {}",
                unknown.join(" ")
            );
        }
        if shares {
            said += "\n\nThese pass alone and fail in one process with each other: they share a static, a folder or a \
                     port. Give each test its own, or let them take turns on a lock.";
        }
        if shares || broken.is_some() || !unknown.is_empty() {
            said += &format!("\n\nTo run them so again:\n  {}", again(program, env));
        }
        Ok((said, false))
    }
}

/// One run of `tests` in one process of their program, as nextest starts it, with a folder of its own for its files.
pub(super) fn start(
    root: &Path,
    program: &Program,
    tests: &[&str],
    env: &[(&'static str, String)],
    ceiling: Duration,
) -> Result<One> {
    let path = program.path.to_str().ok_or("a test program's path is no text")?;
    let args: Vec<&str> = ["--exact"].into_iter().chain(tests.iter().copied()).collect();
    let env: Vec<(&str, &str)> = env.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let mut test = command(root, path, &args, &env)?;
    test.current_dir(&program.cwd).env("CARGO_MANIFEST_DIR", &program.cwd);
    let dir = folder()?;
    let started = Instant::now();
    let ran = once(test, &program.id, &dir, &|| Some(started.elapsed()).filter(|spent| *spent >= ceiling));
    leftovers::end(&dir)?;
    ran
}

/// The command that runs a program's tests in one process again.
fn again(program: &Program, env: &[(&'static str, String)]) -> String {
    let database = if env.iter().any(|(name, _)| *name == postgres::URL_VAR) {
        format!("{}=<a Postgres's url> ", postgres::URL_VAR)
    } else {
        String::new()
    };
    let which = match program.kind.as_str() {
        "lib" | "proc-macro" => "--lib".to_owned(),
        kind => format!("--{kind} {}", program.name),
    };
    let tests: Vec<&str> = program.tests.iter().map(String::as_str).collect();
    format!("{database}cargo test -p {} {which} -- --exact {}", program.package, tests.join(" "))
}

/// Whether a program of tests says that so many passed.
fn passed(said: &str, tests: usize) -> bool {
    said.lines().any(|line| line.starts_with(&format!("test result: ok. {tests} passed;")))
}

/// The tests a program says at its end have failed: under the last `failures:`, after which only its count comes.
fn failures(said: &str) -> Vec<&str> {
    let Some((_, listed)) = said.rsplit_once("\nfailures:\n") else { return Vec::new() };
    listed.lines().map_while(|line| line.strip_prefix("    ")).collect()
}

/// What a program says that a failed test printed.
pub(super) fn words<'a>(said: &'a str, name: &str) -> &'a str {
    let Some((_, after)) = said.split_once(&format!("\n---- {name} stdout ----\n")) else {
        return "nothing: it failed without a word";
    };
    let next = ["\n---- ", "\nfailures:\n"].iter().filter_map(|next| after.find(next)).min();
    after.get(..next.unwrap_or(after.len())).unwrap_or(after).trim()
}

#[cfg(test)]
#[path = "shake_together_tests.rs"]
pub(super) mod tests;
