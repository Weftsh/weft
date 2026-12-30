//! `cargo xtask shake`: the Rust tests, the scenarios of `weft-features` and the tests of scripts under `tools/` a change
//! adds or edits, each run ten times while loops want every processor. Before that, a program's Rust tests together in one
//! process (`shake_together.rs`), each with a clock that jumps (`shake_clock.rs`) and its threads held up (`shake_held_up.rs`).
//!
//! A test that waits for a time and not for what it needs passes on a quiet machine, for its author and in CI, and stops
//! somebody else's change on a busy one. The causes differ, so no lint sees them; what they share is that this shows them.

use std::collections::BTreeSet;
use std::fs::File;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::affected::{changed_files, owner};
use crate::gates::command;
use crate::metadata::{cargo, workspace_packages};
use crate::scenarios::{Named, git, to_run};
use crate::shake_loops::{self, Loops};
use crate::temp_folder::TempFolder;
use crate::{Result, containers, postgres};

const RUNS: usize = 10;
/// For the tests, the scenarios and the scripts' tests together. In CI this is a job beside the others, and with more it would be the longest of a small change (#769).
const LIMIT: Duration = Duration::from_secs(45);
/// Until when what has not come to its end once may go on past its limit, all together: stopped before that, it would not
/// have been tried at all. The scenarios are one process, so of them that is all or nothing; a script's test is by itself.
const CEILING: Duration = Duration::from_secs(180);
const LOOPS_A_PROCESSOR: usize = 10;

const SCENARIOS: &str = "every_user_promise_in_specs_features_holds";
const USAGE: &str = "`shake` takes `--base <commit>` (default origin/main), `--test <name>`, or `--scenario \
                     <file>:<line>` as often as you like; with `--dashboard`, which runs the scenarios that need a \
                     browser, no `--test`; with `--containers`, the change's own tests that make containers, `--base` \
                     alone; or `--script <file>`, one test of a script under tools/, and nothing else";

#[path = "shake_clock.rs"]
mod clock;
#[path = "shake_edited.rs"]
mod edited;
#[path = "shake_held_up.rs"]
mod held_up;
#[path = "shake_dashboard.rs"]
mod in_a_browser;
#[path = "shake_containers.rs"]
mod in_containers;
#[path = "shake_scenarios.rs"]
mod in_scenarios;
#[path = "shake_scripts.rs"]
mod in_scripts;
#[path = "shake_leftovers.rs"]
mod leftovers;
#[path = "shake_results.rs"]
mod results;
#[path = "shake_selection.rs"]
mod selection;
#[path = "shake_together.rs"]
mod together;

use edited::tests_in;
use results::{Ended, Of};
use selection::{Program, apart, by_a_macro, everywhere, is, left_out, list, named, selection};

/// A package and a test of it: by its function's name as found in a file, by its whole path as nextest lists it.
type Test = (String, String);

/// What one start of nextest runs beside the loops.
struct Batch {
    of: Of,
    /// nextest's arguments that choose it.
    selected: Vec<String>,
    /// What is told of: the tests nextest listed, or the scenarios that its one test runs.
    listed: BTreeSet<Test>,
    /// The programs whose tests run before the loops as well: together in one process, and with the clock later.
    programs: Vec<Program>,
    env: Vec<(&'static str, String)>,
    /// The variable cargo reads a runner from, and what starts each test, where that is not `held`'s.
    runner: Option<(String, String)>,
    /// What runs these as root and takes away what they leave, for the tests that make containers.
    held: Option<in_containers::Held>,
}

impl Batch {
    const fn of_tests(selected: Vec<String>, listed: BTreeSet<Test>, programs: Vec<Program>) -> Self {
        Self { of: Of::Tests, selected, listed, programs, env: Vec::new(), runner: None, held: None }
    }
}

/// What runs, and what is said of the tests that do not.
#[derive(Default)]
struct Asked<'a> {
    tests: Vec<Test>,
    /// Those that make containers, which run only when asked for by name.
    containers: Vec<Test>,
    /// The one name asked for, if it was.
    one: Option<&'a str>,
    scenarios: Vec<Named>,
    scripts: Vec<String>,
    /// Said last: before the build it was read past, and `none failed` at the end taken for a pass of these (#2214).
    left: String,
}

pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    // Before the build, which may put another program in this one's place.
    let program = std::env::current_exe()?;
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    if args.contains(&"--script") {
        return in_scripts::run(root, &program, &args);
    }
    if let Some(at) = args.iter().position(|arg| *arg == "--dashboard") {
        args.remove(at);
        return in_a_browser::run(root, &program, &args);
    }
    if let Some(at) = args.iter().position(|arg| *arg == "--containers") {
        args.remove(at);
        return in_containers::run(root, &program, &args);
    }
    let mut asked = asked(root, &args)?;
    let left = std::mem::take(&mut asked.left);
    let last = edited::with_left(shaken(root, &program, asked), &left)?;
    print!("{last}");
    Ok(())
}

fn asked<'a>(root: &Path, args: &[&'a str]) -> Result<Asked<'a>> {
    match args {
        [] => of_the_change(root, "origin/main"),
        ["--base", base] => of_the_change(root, base),
        ["--test", name] if !function(name).is_empty() => {
            let (left, tests) = apart(named(root, name)?);
            let (containers, left): (Vec<Test>, _) =
                left.into_iter().partition(|(package, _)| package == containers::CRATE);
            let mut left = edited::left(&left, None);
            if tests.is_empty() && containers.is_empty() {
                if !left.is_empty() {
                    return Err(format!("{name} is left out, so nothing ran\n{left}").into());
                }
                left = in_containers::NOT_AMONG_THEM.to_owned();
            }
            Ok(Asked { tests, containers, one: Some(name), left, ..Asked::default() })
        }
        _ => Ok(Asked { scenarios: in_scenarios::named(root, args, false)?, ..Asked::default() }),
    }
}

/// Runs what is `asked` for beside the loops, each of which is `program`, and says how each kind of it went.
fn shaken(root: &Path, program: &Path, asked: Asked) -> Result {
    let Asked { tests: chosen, containers, one, scenarios, scripts, .. } = asked;
    let held = (!containers.is_empty()).then(|| in_containers::Held::start(root)).transpose()?;
    let mut batches = Vec::new();
    // With none in a file it is a macro's, in some other crate; but not when the container tests have the name.
    if held.is_none() || !chosen.is_empty() {
        batches.extend(tests(root, &chosen, one)?);
    }
    if let Some(held) = held {
        let batch = tests(root, &containers, one)?;
        batches.extend(batch.map(|batch| in_containers::batch(batch, held)).transpose()?);
    }
    if !scenarios.is_empty() {
        batches.push(in_scenarios::batch(root, scenarios)?);
    }
    if batches.is_empty() && scripts.is_empty() {
        println!("the change adds or edits no Rust test, no scenario and no test of a script that runs here");
        return Ok(());
    }

    let needs_postgres =
        |(package, _): &Test| [postgres::CRATE, postgres::CONTROL_PLANE].contains(&&**package);
    let database = (batches.iter().flat_map(|batch| &batch.listed).any(needs_postgres)
        && std::env::var_os(postgres::URL_VAR).is_none())
    .then(postgres::Throwaway::start)
    .transpose()?;
    for batch in &mut batches {
        batch.env.extend(database.as_ref().map(|database| (postgres::URL_VAR, database.url.clone())));
    }
    let mut all = Vec::new();
    // Before the loops, so that what fails here is never about a busy machine.
    for batch in &batches {
        // One test shares with nobody.
        if one.is_none() {
            all.extend(together::all(root, &batch.programs, &batch.env)?);
        }
        if batch.held.is_none() {
            all.extend(clock::all(root, &batch.programs, &batch.env)?);
        }
        all.extend(held_up::all(root, batch)?);
    }
    let count = LOOPS_A_PROCESSOR * std::thread::available_parallelism()?.get();
    let kinds = u32::try_from(batches.len())? + u32::from(!scripts.is_empty());
    let limit = LIMIT / kinds;
    let tell = |what: String| {
        let seconds = limit.as_secs_f32();
        println!(
            "{what}: {RUNS} runs of each, or as many as fit in {seconds} seconds and one at least, beside {count} \
             loops"
        );
    };
    let loops = Loops::start(count, program, &[shake_loops::COMMAND])?;
    let started = Instant::now();
    for (batch, left) in batches.iter_mut().zip((1..=kinds).rev()) {
        tell(batch.of.count(batch.listed.len()));
        let ceiling = CEILING.saturating_sub(started.elapsed()) / left;
        all.push(shake(root, batch, RUNS, limit, ceiling)?.judge(&batch.listed));
    }
    if !scripts.is_empty() {
        tell(format!("{} of scripts, side by side", Of::Scripts.count(scripts.len())));
        let ceiling = CEILING.saturating_sub(started.elapsed());
        all.push(in_scripts::all(root, &scripts, &folder()?, &|spent, any| {
            is_over(spent, limit, ceiling, any)
        }));
    }
    drop(loops);
    for (said, _) in &all {
        println!("\n{said}");
    }
    if all.iter().all(|(_, passed)| *passed) {
        Ok(())
    } else {
        Err("the tests do not hold in one process, with the clock later, with a thread held up or on a busy machine, or \
             did not run: see above"
            .into())
    }
}

/// The Rust tests, the scenarios and the tests of scripts of the change since `base`.
fn of_the_change(root: &Path, base: &str) -> Result<Asked<'static>> {
    let files = since(root, base)?;
    let (scenarios, browser) = to_run(root, base)?;
    if !browser.is_empty() {
        println!(
            "{} of the dashboard not run here: `cargo xtask shake --dashboard --base {base}` runs them",
            Of::Dashboard.count(browser.len())
        );
    }
    let (left, tests) = apart(tests_of(root, &files)?);
    let left = match left.as_slice() {
        [] => String::new(),
        left => edited::left(left, Some((base, &edited::edited(root, base, &files)?))),
    };
    let scripts = in_scripts::among(root, &files)?;
    Ok(Asked { tests, scenarios, scripts, left, ..Asked::default() })
}

/// Builds the tests of those `chosen`, or those of the `one` name asked for; nothing when there is none.
fn tests(root: &Path, chosen: &[Test], one: Option<&str>) -> Result<Option<Batch>> {
    let selected = match one {
        // No file has it, but one has the word: a macro makes a test of it, and only nextest knows in which package.
        Some(name) if chosen.is_empty() => everywhere(function(name)),
        None if chosen.is_empty() => return Ok(None),
        _ => selection(chosen),
    };
    let programs = list(root, &selected)?;
    let listed: BTreeSet<Test> = programs.iter().flat_map(Program::listed).collect();
    for (package, name) in chosen.iter().filter(|found| !listed.iter().any(|test| is(test, found))) {
        println!("not run: {package} {name}: nextest does not list it (a macro's, or another system's)");
    }
    match one {
        Some(name) if listed.is_empty() => Err(format!("nextest lists no test named {name}").into()),
        _ if listed.is_empty() => Ok(None),
        _ => Ok(Some(Batch::of_tests(selected, listed, programs))),
    }
}

/// What CI shakes of a change.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Its Rust tests, its scenarios of `weft-features` and its tests of scripts.
    pub(crate) here: bool,
    /// Its scenarios that need a browser.
    pub(crate) dashboard: bool,
    /// The tests that make containers which it adds or edits itself.
    pub(crate) containers: bool,
}

/// Whether CI shakes this change: a pull request alone, and only for a test of its own or a scenario named for it
/// that would run there. It is compared with the `main` it was merged into, `HEAD`'s first parent: the base GitHub names
/// often trails that, and what `main` got since would count as this change's.
pub(crate) fn wanted(root: &Path, event: Option<&str>) -> Result<Wanted> {
    if event != Some("pull_request") {
        return Ok(Wanted::default());
    }
    // Without that commit the jobs start, and say what is wrong.
    let Some(files) = changed_files(root, "HEAD^1")? else {
        return Ok(Wanted { here: true, dashboard: true, containers: true });
    };
    let scripts = in_scripts::among(root, &files)?;
    let tests = tests_of(root, &files)?;
    let runs = |(package, name): &Test| left_out(package, name).is_none() && !by_a_macro(name);
    let (scenarios, browser) = to_run(root, "HEAD^1")?;
    let here = tests.iter().any(runs) || !scenarios.is_empty() || !scripts.is_empty();
    let containers = !in_containers::own(root, "HEAD^1", &files)?.is_empty();
    Ok(Wanted { here, dashboard: !browser.is_empty(), containers })
}

fn plural(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// The files that differ from where the change began, so not those `main` got since.
fn since(root: &Path, base: &str) -> Result<Vec<String>> {
    changed_files(root, &began(root, base)?)?.ok_or_else(|| unknown(base))
}

/// The commit the change since `base` began at. A clone too shallow to say compares with the base itself.
fn began(root: &Path, base: &str) -> Result<String> {
    let commit = format!("{base}^{{commit}}");
    let began = match git(root, &["merge-base", base, "HEAD"])? {
        None => git(root, &["rev-parse", "--verify", "--quiet", &commit])?,
        began => began,
    };
    began.map(|began| began.trim().to_owned()).ok_or_else(|| unknown(base))
}

fn unknown(base: &str) -> Box<dyn std::error::Error> {
    format!("{base} is no commit this clone has: `git fetch` it, or give another --base").into()
}

/// A test's own name: nextest prints it with the path of its module, and that is what gets pasted.
fn function(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

fn tests_of(root: &Path, files: &[String]) -> Result<BTreeSet<Test>> {
    in_packages(root, files, |_, text| Ok(tests_in(text)))
}

/// The tests that `tests` finds in the text of each Rust file of `files` that is there, with the file's package.
fn in_packages(
    root: &Path,
    files: &[String],
    tests: impl Fn(&str, &str) -> Result<Vec<edited::Found>>,
) -> Result<BTreeSet<Test>> {
    let packages = workspace_packages(root)?;
    let mut found = BTreeSet::new();
    for file in files.iter().filter(|file| file.ends_with(".rs") && root.join(file).exists()) {
        let Some(package) = owner(file, &packages) else { continue };
        let text = std::fs::read_to_string(root.join(file))?;
        found.extend(tests(file, &text)?.into_iter().map(|test| (package.to_owned(), test.name)));
    }
    Ok(found)
}

/// Whether a batch is stopped now: at its limit, or later when not `any` of it had come to its end by then.
fn is_over(spent: Duration, limit: Duration, ceiling: Duration, any: bool) -> bool {
    spent >= limit && (spent >= ceiling || any)
}

/// Where what runs has its files, gone once it is dropped.
fn folder() -> std::io::Result<TempFolder> {
    TempFolder::made("shake")
}

/// Runs a batch until each of it had its `runs` or its time is over, and ends whatever it left running.
fn shake(root: &Path, batch: &mut Batch, runs: usize, limit: Duration, ceiling: Duration) -> Result<Ended> {
    let dir = folder()?;
    let (json, log) = (dir.join("json"), dir.join("log"));
    let runs = runs.to_string();
    let mut args = vec!["nextest", "run", "--locked", "--no-fail-fast", "--stress-count", &runs];
    args.extend(["--message-format", "libtest-json", "--failure-output", "never", "--status-level", "all"]);
    args.extend(["--final-status-level", "none", "--color", "never", "--no-input-handler"]);
    args.extend(batch.selected.iter().map(String::as_str));
    let runner = batch.held.as_ref().map(|held| &held.runner).or(batch.runner.as_ref());
    let env = batch.env.iter().map(|(name, value)| (*name, value.as_str()));
    let env = env.chain(runner.map(|(name, value)| (name.as_str(), value.as_str())));
    let env: Vec<(&str, &str)> = env.chain([("NEXTEST_EXPERIMENTAL_LIBTEST_JSON", "1")]).collect();
    let mut nextest = command(root, &cargo(), &args, &env)?
        .env(leftovers::MARK, &*dir)
        .stdout(File::create(&json)?)
        .stderr(File::create(&log)?)
        .spawn()?;
    let read =
        |path: &Path| Ok::<_, std::io::Error>(String::from_utf8_lossy(&std::fs::read(path)?).into_owned());
    let started = Instant::now();
    let tried = |json: &str| batch.of.tried(json, &batch.listed);
    let mut stopped = None;
    let status = loop {
        if let Some(status) = nextest.try_wait()? {
            break status;
        }
        let spent = started.elapsed();
        if stopped.is_none() && spent >= limit && is_over(spent, limit, ceiling, tried(&read(&json)?)) {
            if let Some(held) = &mut batch.held {
                held.note()?;
            }
            // nextest stops its tests, and kills those that do not end in ten seconds.
            let asked = Command::new("kill").args(["-TERM", &nextest.id().to_string()]).status()?;
            stopped = asked.success().then_some(spent);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if let Some(held) = &mut batch.held {
        held.end()?;
    }
    leftovers::end(&dir)?;
    let (json, log, success) = (read(&json)?, read(&log)?, status.success());
    Ok(Ended { of: batch.of, json, log, stopped, success })
}

#[cfg(test)]
#[path = "shake_tests.rs"]
mod tests;
