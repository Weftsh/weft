//! The tests of scripts under `tools/` under `shake`, those a change adds or edits or the one `--script` names: a
//! `_test.sh` or `_test.py` that `cargo xtask check` runs, or one of node's that xtask's own tests do. Each is started as
//! they start it, again and again beside the loops, and needs no build.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::results::{Of, Ran, Runs, end};
use super::{CEILING, LIMIT, LOOPS_A_PROCESSOR, RUNS, USAGE, folder, is_over, leftovers};
use crate::shake_loops::{self, Loops};
use crate::{Result, scan, test_files, tools_lib};

/// Runs the file `args` name beside the loops, each of which is `program`.
pub(super) fn run(root: &Path, program: &Path, args: &[&str]) -> Result {
    let file = match args {
        ["--script", file] if !file.starts_with("--") => *file,
        _ => return Err(USAGE.into()),
    };
    refuse_any_other(root, file)?;
    let count = LOOPS_A_PROCESSOR * std::thread::available_parallelism()?.get();
    println!("{file}: {RUNS} runs, or as many as fit in {} seconds, beside {count} loops", LIMIT.as_secs());
    let loops = Loops::start(count, program, &[shake_loops::COMMAND])?;
    let dir = folder()?;
    let ran = shake(root, file, &dir.join("0"), &|spent, any| is_over(spent, LIMIT, CEILING, any));
    drop(loops);
    let (said, passed) = judge(file, ran?);
    println!("\n{said}");
    if passed { Ok(()) } else { Err("the test does not hold on a busy machine: see above".into()) }
}

/// Fails when `file` is none of those tests. git says what is there, so that each has one name, with no `..` in it.
fn refuse_any_other(root: &Path, file: &str) -> Result {
    let there = root.join(file).is_file() && scan::repo_files(root)?.iter().any(|one| one == file);
    if there && !among(root, &[file.to_owned()])?.is_empty() {
        return Ok(());
    }
    let why = if there { "is no test that `--script` runs" } else { "is no file of this repository" };
    Err(format!(
        "{file} {why}: it takes a `_test.sh` or `_test.py` in tools/lib/ or tools/factory/, or a `*.test.mjs` anywhere \
         under tools/ that no script under web/ runs, by its path from the top of the repository"
    )
    .into())
}

/// Those of `files` that are there and are one of those tests.
pub(super) fn among(root: &Path, files: &[String]) -> Result<Vec<String>> {
    let there = files.iter().filter(|file| root.join(file).is_file()).cloned();
    let (mut found, others): (Vec<_>, Vec<_>) = there.partition(|file| tools_lib::takes(file));
    // Only then, as it reads what the scripts under `web/` run.
    if others.iter().any(|file| test_files::is_of_the_tools(file)) {
        found.extend(test_files::of_the_tools(root, &others)?);
    }
    Ok(found)
}

/// Runs `files` side by side, each in a folder of its own inside `dir` until it had its runs or `is_over` says so of it,
/// as one after another would leave the later ones untried. What to tell of them, and whether none failed.
pub(super) fn all(
    root: &Path,
    files: &[String],
    dir: &Path,
    is_over: &(dyn Fn(Duration, bool) -> bool + Sync),
) -> (String, bool) {
    let one = |at: usize, file: &str| {
        shake(root, file, &dir.join(at.to_string()), is_over)
            .map_or_else(|error| (format!("its runs broke off: {error}"), false), |ran| judge(file, ran))
    };
    let ended: Vec<(String, bool)> = std::thread::scope(|scope| {
        let one = &one;
        let running: Vec<_> =
            files.iter().enumerate().map(|(at, file)| scope.spawn(move || one(at, file))).collect();
        let broke_off = |_| ("its runs broke off".to_owned(), false);
        running.into_iter().map(|file| file.join().unwrap_or_else(broke_off)).collect()
    });
    let said: Vec<String> =
        files.iter().zip(&ended).map(|(file, (said, _))| format!("{file}: {said}")).collect();
    (said.join("\n\n"), ended.iter().all(|(_, passed)| *passed))
}

/// How often the file came to its end, and after how long it was stopped, if it was.
type Shaken = (Ran, Option<Duration>);

/// What to tell of the file's runs, and whether that is a pass.
fn judge(file: &str, (ran, stopped): Shaken) -> (String, bool) {
    let test = (file.to_owned(), String::new());
    let listed = BTreeSet::from([test.clone()]);
    let ran = BTreeMap::from([(test, ran)]);
    Runs { of: Of::Scripts, ran, runner: "the file", log: "", stopped, success: true }.judge(&listed)
}

/// Runs the file until it had its runs, or until `is_over` says so of the time spent and whether a run came to its end.
/// Each run makes `dir` and has it to itself, and it is gone after the run, with whatever that left running.
fn shake(root: &Path, file: &str, dir: &Path, is_over: &dyn Fn(Duration, bool) -> bool) -> Result<Shaken> {
    let started = Instant::now();
    let mut ran = Ran::default();
    while ran.runs < RUNS {
        let any = ran.runs > 0;
        let over = || Some(started.elapsed()).filter(|spent| is_over(*spent, any));
        if let Some(spent) = over() {
            return Ok((ran, Some(spent)));
        }
        std::fs::create_dir(dir)?;
        let run = once(command(root, file), file, dir, &over);
        leftovers::end(dir)?;
        std::fs::remove_dir_all(dir)?;
        let One { stopped, failed, said } = run?;
        // The other kinds say how it went by how they end alone.
        let failed = failed || (stopped.is_some() && is_nodes(file) && !failed_cases(&said).is_empty());
        if failed || stopped.is_none() {
            ran.runs += 1;
        }
        if failed {
            ran.failed += 1;
            if ran.failed == 1 {
                ran.words = first_words(file, &said);
            }
        }
        if stopped.is_some() {
            return Ok((ran, stopped));
        }
    }
    Ok((ran, None))
}

/// One run: after how long it was stopped, if it was, whether it failed, and what it had printed until then.
pub(super) struct One {
    pub(super) stopped: Option<Duration>,
    pub(super) failed: bool,
    pub(super) said: String,
}

/// Runs `test`, which is `name`'s, with its files in `dir`, until it ends or `over` says after how long it is stopped.
pub(super) fn once(
    mut test: Command,
    name: &str,
    dir: &Path,
    over: &dyn Fn() -> Option<Duration>,
) -> Result<One> {
    // Beside each other, so that the test finds nothing in its own. One letter: a socket's path has 108 bytes at most.
    let (tmp, log) = (dir.join("t"), dir.join("log"));
    std::fs::create_dir(&tmp)?;
    let printed = File::create(&log)?;
    test.env(leftovers::MARK, &tmp).stdin(Stdio::null()).stdout(printed.try_clone()?).stderr(printed);
    // One at a time: on a Mac, a script forked while another's start makes its pipe keeps that pipe, and the other's
    // start waits until it ends. `start` says how.
    let mut test = tools_lib::start(&mut test).map_err(|error| format!("{name} does not start: {error}"))?;
    let said = || Ok::<_, std::io::Error>(String::from_utf8_lossy(&std::fs::read(&log)?).into_owned());
    loop {
        if let Some(status) = test.try_wait()? {
            return Ok(One { stopped: None, failed: !status.success(), said: said()? });
        }
        if let Some(spent) = over() {
            // Read first: ending what a case started can make it fail.
            let said = said();
            test.kill()?;
            leftovers::end(dir)?;
            test.wait()?;
            return Ok(One { stopped: Some(spent), failed: false, said: said? });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// As its own runner starts it: `tools_lib` knows none of node's.
fn command(root: &Path, file: &str) -> Command {
    let nodes = || test_files::command(root, "node", &[file.to_owned()]);
    tools_lib::command(root, file).unwrap_or_else(nodes).0
}

fn is_nodes(file: &str) -> bool {
    file.ends_with(".test.mjs")
}

/// What to tell of a failed run that printed `said`: its last lines, and ahead of them the failed cases of a file of
/// node's, which names each where it ended, however far above.
fn first_words(file: &str, said: &str) -> String {
    let failed = if is_nodes(file) { failed_cases(said) } else { Vec::new() };
    if failed.is_empty() { end(said) } else { format!("{}\n\n{}", failed.join("\n"), end(said)) }
}

/// The failed cases node's report names, each once, which it does as soon as one ends and again in its summary:
/// `✖ keeps its order (1.5ms)`, further in under a suite, and read with colours in it too. One marked as to do fails
/// nothing, and has `# TODO` after the time.
fn failed_cases(report: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in report.lines() {
        let mut parts = line.split('\u{1b}');
        let first = parts.next().unwrap_or_default().to_owned();
        let bare = parts.fold(first, |bare, part| bare + part.split_once('m').map_or(part, |(_, text)| text));
        let bare = bare.trim();
        if bare.starts_with("✖ ") && bare.ends_with("ms)") && !found.iter().any(|one| one == bare) {
            found.push(bare.to_owned());
        }
    }
    found
}

#[cfg(test)]
#[path = "shake_scripts_tests.rs"]
mod tests;
