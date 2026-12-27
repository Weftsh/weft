//! `cargo xtask shake`: the Rust tests and the scenarios of `weft-features` a change adds or edits, each run ten times
//! while loops want every processor.
//!
//! A test that waits for a time and not for what it needs passes on a quiet machine, for its author and in CI, and stops
//! somebody else's change on a busy one. The causes differ, so no lint sees them; what they share is that this shows them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::affected::{changed_files, owner};
use crate::gates::{command, has_tool};
use crate::metadata::{cargo, field, workspace_packages};
use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::scenarios::to_run;
use crate::shake_loops::{self, Loops};
use crate::{Result, containers, images, postgres};

const RUNS: usize = 10;
/// For the tests and the scenarios together. In CI this is a job beside the others, and with more it would be the longest of a small change (#769).
const LIMIT: Duration = Duration::from_secs(45);
/// Until when what has not come to its end once may go on past its limit, all together: stopped before that, it would not
/// have been tried at all. The scenarios are one process, so of them that is all or nothing.
const CEILING: Duration = Duration::from_secs(180);
const LOOPS_A_PROCESSOR: usize = 10;
/// How many names one filter of nextest's holds: the system takes no argument over 128 KiB.
const NAMES: usize = 500;

const SCENARIOS: &str = "every_user_promise_in_specs_features_holds";
const USAGE: &str = "`shake` takes `--base <commit>` (default origin/main), `--test <name>`, or `--scenario \
                     <file>:<line>` as often as you like; with `--dashboard`, which runs the scenarios that need a \
                     browser, no `--test`; or `--script <file>`, one test of a script under tools/, and nothing else";

#[path = "shake_dashboard.rs"]
mod in_a_browser;
#[path = "shake_scenarios.rs"]
mod in_scenarios;
#[path = "shake_scripts.rs"]
mod in_scripts;
#[path = "shake_leftovers.rs"]
mod leftovers;
#[path = "shake_results.rs"]
mod results;

use results::{Ended, Of};

/// A package and a test of it: by its function's name as found in a file, by its whole path as nextest lists it.
type Test = (String, String);

/// What one start of nextest runs beside the loops.
struct Batch {
    of: Of,
    /// nextest's arguments that choose it.
    selected: Vec<String>,
    /// What is told of: the tests nextest listed, or the scenarios that its one test runs.
    listed: BTreeSet<Test>,
    env: Vec<(&'static str, String)>,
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
    let changed = |base| {
        let tests = since(root, base)?;
        let (scenarios, browser) = to_run(root, base)?;
        if !browser.is_empty() {
            println!(
                "{} of the dashboard not run here: `cargo xtask shake --dashboard --base {base}` runs them",
                Of::Dashboard.count(browser.len())
            );
        }
        Ok::<_, Box<dyn std::error::Error>>((tests, scenarios))
    };
    let ((found, scenarios), one) = match args.as_slice() {
        [] => (changed("origin/main")?, None),
        ["--base", base] => (changed(base)?, None),
        ["--test", name] if !function(name).is_empty() => ((named(root, name)?, Vec::new()), Some(*name)),
        _ => ((BTreeSet::new(), in_scenarios::named(root, &args, false)?), None),
    };
    let mut batches: Vec<Batch> = tests(root, found, one)?.into_iter().collect();
    if !scenarios.is_empty() {
        batches.push(in_scenarios::batch(root, scenarios)?);
    }
    if batches.is_empty() {
        println!("the change adds or edits no Rust test and no scenario that runs here");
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
    let count = LOOPS_A_PROCESSOR * std::thread::available_parallelism()?.get();
    let limit = LIMIT / u32::try_from(batches.len())?;
    let loops = Loops::start(count, &program, &[shake_loops::COMMAND])?;
    let started = Instant::now();
    let mut all = Vec::new();
    for (batch, left) in batches.iter().zip((1..=u32::try_from(batches.len())?).rev()) {
        let (what, seconds) = (batch.of.count(batch.listed.len()), limit.as_secs_f32());
        println!(
            "{what}: {RUNS} runs of each, or as many as fit in {seconds} seconds and one at least, beside {count} \
             loops"
        );
        let ceiling = CEILING.saturating_sub(started.elapsed()) / left;
        all.push(shake(root, batch, limit, ceiling)?.judge(&batch.listed));
    }
    drop(loops);
    for (said, _) in &all {
        println!("\n{said}");
    }
    if all.iter().all(|(_, passed)| *passed) {
        Ok(())
    } else {
        Err("the tests do not hold on a busy machine, or did not run: see above".into())
    }
}

/// Builds the tests of those `found` that run here, or those of the `one` name asked for; nothing when there is none.
fn tests(root: &Path, found: BTreeSet<Test>, one: Option<&str>) -> Result<Option<Batch>> {
    let (left, chosen): (Vec<Test>, Vec<Test>) =
        found.into_iter().partition(|(package, name)| left_out(package, name).is_some());
    for (package, name) in &left {
        println!("left out: {package} {name}: {}", left_out(package, name).unwrap_or_default());
    }
    let selected = match one {
        Some(name) if !left.is_empty() && chosen.is_empty() => {
            return Err(format!("{name} is left out, so nothing ran").into());
        }
        // No file has it, but one has the word: a macro makes a test of it, and only nextest knows in which package.
        Some(name) if chosen.is_empty() => everywhere(function(name)),
        None if chosen.is_empty() => return Ok(None),
        _ => selection(&chosen),
    };
    let listed = list(root, &selected)?;
    for (package, name) in chosen.iter().filter(|found| !listed.iter().any(|test| is(test, found))) {
        println!("not run: {package} {name}: nextest does not list it (a macro's, or another system's)");
    }
    match one {
        Some(name) if listed.is_empty() => Err(format!("nextest lists no test named {name}").into()),
        _ if listed.is_empty() => Ok(None),
        _ => Ok(Some(Batch { of: Of::Tests, selected, listed, env: Vec::new() })),
    }
}

/// What CI shakes of a change.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Its Rust tests and its scenarios of `weft-features`.
    pub(crate) here: bool,
    /// Its scenarios that need a browser.
    pub(crate) dashboard: bool,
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
        return Ok(Wanted { here: true, dashboard: true });
    };
    let tests = tests_of(root, &files)?;
    let runs = |(package, name): &Test| left_out(package, name).is_none() && !by_a_macro(name);
    let (scenarios, browser) = to_run(root, "HEAD^1")?;
    Ok(Wanted { here: tests.iter().any(runs) || !scenarios.is_empty(), dashboard: !browser.is_empty() })
}

/// Why a test does not run here, if it does not.
fn left_out(package: &str, name: &str) -> Option<&'static str> {
    match package {
        containers::CRATE => Some("the tests of this crate need root"),
        images::CRATE => Some("the tests of this crate build images"),
        _ if name == SCENARIOS => Some(
            "it is every scenario in one test: those the change adds or edits are run without the rest, and \
             `cargo xtask shake --scenario <file>:<line>` runs one",
        ),
        _ => None,
    }
}

fn plural(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// The tests in the Rust files that differ from where the change began, so not in those `main` got since.
fn since(root: &Path, base: &str) -> Result<BTreeSet<Test>> {
    let began = Command::new("git").args(["merge-base", base, "HEAD"]).current_dir(root).output()?;
    let began = String::from_utf8_lossy(&began.stdout).trim().to_owned();
    // A clone too shallow to say where that was compares with the base itself.
    let Some(files) = changed_files(root, if began.is_empty() { base } else { &began })? else {
        return Err(
            format!("{base} is no commit this clone has: `git fetch` it, or give another --base").into()
        );
    };
    tests_of(root, &files)
}

/// A test's own name: nextest prints it with the path of its module, and that is what gets pasted.
fn function(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

/// The tests of that name in any file; none when a file has the word and it is no test there.
fn named(root: &Path, name: &str) -> Result<BTreeSet<Test>> {
    let name = function(name);
    let files = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "-z", "*.rs"])
        .current_dir(root)
        .output()?;
    let text = |file: &String| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let files = String::from_utf8_lossy(&files.stdout);
    // Only these are read as code, which takes seconds for all there are.
    let files: Vec<String> =
        files.split_terminator('\0').map(str::to_owned).filter(|file| text(file).contains(name)).collect();
    let mut found = tests_of(root, &files)?;
    found.retain(|(_, found)| found == name);
    // In code: a build of every package is too much for a word in a comment.
    let has_the_word = |file: &String| {
        code(&text(file)).split(|c: char| c != '_' && !c.is_alphanumeric()).any(|word| word == name)
    };
    if found.is_empty() && !files.iter().any(has_the_word) {
        return Err(format!("no Rust file has a test named {name}").into());
    }
    Ok(found)
}

fn tests_of(root: &Path, files: &[String]) -> Result<BTreeSet<Test>> {
    let packages = workspace_packages(root)?;
    let mut found = BTreeSet::new();
    for file in files.iter().filter(|file| file.ends_with(".rs") && root.join(file).exists()) {
        let Some(package) = owner(file, &packages) else { continue };
        let text = std::fs::read_to_string(root.join(file))?;
        found.extend(tests_in(&text).into_iter().map(|name| (package.to_owned(), name)));
    }
    Ok(found)
}

fn code(text: &str) -> String {
    blank_literals(&strip_comments_preserving_newlines(text))
}

/// The names of the functions under `#[test]`, `#[tokio::test]` and their like. One that a macro names is `$case`.
fn tests_in(text: &str) -> Vec<String> {
    let code = code(text);
    let mut names = Vec::new();
    let mut marked = false;
    let mut rest = code.as_str();
    while let Some(at) = rest.find(|c: char| c == '#' || c == '$' || c == '_' || c.is_alphanumeric()) {
        rest = rest.get(at..).unwrap_or_default();
        if let Some(attribute) = rest.strip_prefix("#[") {
            let path = attribute.split(['(', ']', '=']).next().unwrap_or_default();
            marked |= path.rsplit("::").next().is_some_and(|last| last.trim() == "test");
            rest = attribute;
            continue;
        }
        let word = rest.find(|c: char| !(c == '$' || c == '_' || c.is_alphanumeric())).unwrap_or(rest.len());
        let (word, after) = rest.split_at(word.max(1));
        rest = after;
        if marked && word == "fn" {
            marked = false;
            let name = after.trim_start();
            let end = name.find(['(', '<']).unwrap_or(name.len());
            names.push(name.get(..end).unwrap_or_default().trim().to_owned());
        }
    }
    names
}

/// Whether a macro names the test: `$case` is no name, and would be an end of line to nextest.
fn by_a_macro(name: &str) -> bool {
    name.contains('$')
}

/// Whether the test nextest lists is the one found in a file.
fn is(listed: &Test, found: &Test) -> bool {
    listed.0 == found.0 && function(&listed.1) == found.1
}

/// nextest's arguments for these tests, wherever in their package they are: a module's path does not follow its file's.
fn selection(tests: &[Test]) -> Vec<String> {
    let mut packages: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (package, name) in tests {
        let name = Some(name.as_str()).filter(|name| !by_a_macro(name));
        packages.entry(package).or_default().extend(name);
    }
    packages.retain(|_, names| !names.is_empty());
    let mut args = Vec::new();
    for (package, names) in packages {
        args.extend(["-p".to_owned(), package.to_owned()]);
        for names in names.chunks(NAMES) {
            let filter = format!("package(={package}) and test(/(^|::)({})$/)", names.join("|"));
            args.extend(["-E".to_owned(), filter]);
        }
    }
    args
}

/// nextest's arguments for the tests of that name in every package but those left out.
fn everywhere(name: &str) -> Vec<String> {
    let filter = format!("test(/(^|::){name}$/)");
    let args = ["--workspace", "--exclude", containers::CRATE, "--exclude", images::CRATE, "-E", &filter];
    args.map(str::to_owned).to_vec()
}

/// Builds the tests, and says which of them nextest has.
fn list(root: &Path, selected: &[String]) -> Result<BTreeSet<Test>> {
    if selected.is_empty() {
        return Ok(BTreeSet::new());
    }
    if !has_tool(&cargo(), &["nextest", "--version"]) {
        return Err("cargo-nextest is not installed: `cargo install cargo-nextest --locked`".into());
    }
    println!("building {}", selected.join(" "));
    let mut args = vec!["nextest", "list", "--locked", "--message-format", "json"];
    args.extend(selected.iter().map(String::as_str));
    let output = command(root, &cargo(), &args, &[])?.stderr(Stdio::inherit()).output()?;
    if !output.status.success() {
        return Err(format!("the tests were not built: nextest ended with {}", output.status).into());
    }
    let json: Value = serde_json::from_slice(&output.stdout)?;
    let suites = field(&json, "rust-suites").as_object().ok_or("nextest listed no suites")?;
    let mut listed = BTreeSet::new();
    for suite in suites.values() {
        let package = field(suite, "package-name").as_str().ok_or("nextest listed a suite of no package")?;
        let tests = field(suite, "testcases").as_object().into_iter().flatten();
        let ours = tests.filter(|(_, test)| field(field(test, "filter-match"), "status") == "matches");
        listed.extend(ours.map(|(name, _)| (package.to_owned(), name.clone())));
    }
    Ok(listed)
}

/// Whether a batch is stopped now: at its limit, or later when not `any` of it had come to its end by then.
fn is_over(spent: Duration, limit: Duration, ceiling: Duration, any: bool) -> bool {
    spent >= limit && (spent >= ceiling || any)
}

/// Runs a batch until each of it had its runs or its time is over, and ends whatever it left running.
fn shake(root: &Path, batch: &Batch, limit: Duration, ceiling: Duration) -> Result<Ended> {
    let dir = std::env::temp_dir().join(format!("weft-shake-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let (json, log) = (dir.join("json"), dir.join("log"));
    let runs = RUNS.to_string();
    let mut args = vec!["nextest", "run", "--locked", "--no-fail-fast", "--stress-count", &runs];
    args.extend(["--message-format", "libtest-json", "--failure-output", "never", "--status-level", "all"]);
    args.extend(["--final-status-level", "none", "--color", "never", "--no-input-handler"]);
    args.extend(batch.selected.iter().map(String::as_str));
    let env = batch.env.iter().map(|(name, value)| (*name, value.as_str()));
    let env: Vec<(&str, &str)> = env.chain([("NEXTEST_EXPERIMENTAL_LIBTEST_JSON", "1")]).collect();
    let mut nextest = command(root, &cargo(), &args, &env)?
        .env(leftovers::MARK, &dir)
        .stdout(File::create(&json)?)
        .stderr(File::create(&log)?)
        .spawn()?;
    let read =
        |path: &Path| Ok::<_, std::io::Error>(String::from_utf8_lossy(&std::fs::read(path)?).into_owned());
    let started = Instant::now();
    let mut stopped = None;
    let status = loop {
        if let Some(status) = nextest.try_wait()? {
            break status;
        }
        let spent = started.elapsed();
        if stopped.is_none() && spent >= limit && is_over(spent, limit, ceiling, results::any(&read(&json)?))
        {
            // nextest stops its tests, and kills those that do not end in ten seconds.
            let asked = Command::new("kill").args(["-TERM", &nextest.id().to_string()]).status()?;
            stopped = asked.success().then_some(spent);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    leftovers::end(&dir)?;
    let (json, log, success) = (read(&json)?, read(&log)?, status.success());
    std::fs::remove_dir_all(&dir)?;
    Ok(Ended { of: batch.of, json, log, stopped, success })
}

#[cfg(test)]
#[path = "shake_tests.rs"]
mod tests;
