//! The scenarios a change adds or edits, one a line, so that they can be run without the rest of their file, and after
//! them some that use a step it changes (`scenario_steps.rs`).
//!
//! A scenario is compared with those its file had before, by all that decides how it runs: its own lines, its
//! `Background`s and the tags above it. So one that only moved down its file is not named, nor one whose neighbour
//! changed, which the line numbers of a diff cannot always tell.

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::affected::changed_files;
use crate::scenario_steps;

#[path = "scenario_reader.rs"]
mod reader;

pub(crate) use reader::{Scenario, Step, read};

const FEATURES: &str = "specs/features/";
/// Where the tags stand whose scenarios a script carries out.
const SCRIPTED: &str = "crates/features/src/scripted.rs";

/// Where a scenario stands, `specs/features/replicas.feature:46`, and its name.
pub(crate) type Named = (String, String);

#[derive(Debug, Default, PartialEq, Eq)]
struct Since {
    /// Those `weft-features` or the dashboard's tests run, and then what steps add to them.
    run: Vec<String>,
    /// Those of them that need no browser, so `weft-features` runs them.
    here: Vec<Named>,
    /// Those of them that need one, so the dashboard's tests run them.
    browser: Vec<Named>,
    /// The others, each with what does run it.
    elsewhere: Vec<String>,
    /// What is not run for the steps it changes.
    unrun: Vec<String>,
}

pub(crate) fn run(root: &Path, base: &str) -> Result {
    let since = since(root, base)?;
    for named in &since.elsewhere {
        eprintln!("left out: {named}");
    }
    for said in &since.unrun {
        eprintln!("{said}");
    }
    if since.run.is_empty() {
        eprintln!(
            "no scenario that weft-features or the dashboard's tests run was added or edited since {base}, or uses a \
             step that was"
        );
    }
    for named in &since.run {
        println!("{named}");
    }
    Ok(())
}

/// The scenarios that the change since `base` has to run: those of `weft-features`, and those of the dashboard's tests.
pub(crate) fn to_run(root: &Path, base: &str) -> Result<(Vec<Named>, Vec<Named>)> {
    let since = since(root, base)?;
    Ok((since.here, since.browser))
}

/// The scenario that stands at `place`, `<file>:<line>` with or without the path to the file: one of the dashboard's
/// tests where a `browser` is to run it, and else one of `weft-features`.
pub(crate) fn at(root: &Path, place: &str, browser: bool) -> Result<Named> {
    let parsed = place.rsplit_once(':').and_then(|(file, line)| Some((file, line.parse::<usize>().ok()?)));
    let (file, line) =
        parsed.ok_or_else(|| format!("{place:?} is no `<file>:<line>` like replicas.feature:46"))?;
    let folder = if browser { "dashboard/" } else { "" };
    let file = match file.strip_prefix(FEATURES) {
        Some(_) => file.to_owned(),
        None => format!("{FEATURES}{folder}{file}"),
    };
    let text = std::fs::read_to_string(root.join(&file)).map_err(|why| format!("{file}: {why}"))?;
    let place = format!("{file}:{line}");
    let scenario = read(&text).into_iter().find(|scenario| scenario.line == line).ok_or_else(|| {
        format!(
            "{place}: no scenario stands there: give the line of a `Scenario:`, or of a row of `Examples`"
        )
    })?;
    let other = || match (in_a_browser(&scenario.tags), browser) {
        (true, false) => Some("Playwright runs it, in a browser, with `--dashboard`".to_owned()),
        (false, true) => Some("weft-features runs it, without `--dashboard`".to_owned()),
        _ => None,
    };
    if let Some(how) = elsewhere(&file, &scenario.tags, &scripts(root)?).or_else(other) {
        let runner = if browser { "the dashboard's tests" } else { "weft-features" };
        return Err(format!("{place} is not run by {runner}: {how}").into());
    }
    Ok((place, scenario.name))
}

fn since(root: &Path, base: &str) -> Result<Since> {
    // Where the change began, so that what `main` got since is not named as the change's. A clone too shallow to say
    // compares with the base itself.
    let began = git(root, &["merge-base", base, "HEAD"])?;
    let began = began.as_deref().map_or(base, str::trim);
    let Some(files) = changed_files(root, began)? else {
        return Err(
            format!("{base} is not a commit this clone has: `git fetch` it, or give another --base").into()
        );
    };
    let scripts = scripts(root)?;
    let mut since = Since::default();
    for file in files.iter().filter(|file| is_feature(file)) {
        let path = root.join(file);
        if !path.exists() {
            continue;
        }
        let before = git(root, &["show", &format!("{began}:{file}")])?.unwrap_or_default();
        let after = std::fs::read_to_string(path).map_err(|why| format!("{file}: {why}"))?;
        for scenario in touched(&before, &after) {
            match elsewhere(file, &scenario.tags, &scripts) {
                Some(how) => since.elsewhere.push(format!("{}: {how}", scenario.named(file))),
                None => since.runs(file, &scenario),
            }
        }
    }
    let steps = scenario_steps::since(root, began, &files, &since.run)?;
    for (file, scenario) in &steps.run {
        since.runs(file, scenario);
    }
    since.unrun = steps.unrun;
    Ok(since)
}

impl Since {
    /// The one way in for a scenario that is run, be it for its own lines or for a step it uses, so that whatever runs
    /// what is named here runs both.
    fn runs(&mut self, file: &str, scenario: &Scenario) {
        self.run.push(scenario.named(file));
        let of = if in_a_browser(&scenario.tags) { &mut self.browser } else { &mut self.here };
        of.push((format!("{file}:{}", scenario.line), scenario.name.clone()));
    }
}

/// Every scenario that `weft-features` or the dashboard's tests run, with its file, by file and line.
pub(crate) fn all_run(root: &Path) -> Result<Vec<(String, Scenario)>> {
    let scripts = scripts(root)?;
    let mut all = Vec::new();
    let mut files = crate::scan::repo_files(root)?;
    files.retain(|file| is_feature(file) && root.join(file).exists());
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(root.join(&file)).map_err(|why| format!("{file}: {why}"))?;
        let mut scenarios = read(&text);
        scenarios.retain(|scenario| elsewhere(&file, &scenario.tags, &scripts).is_none());
        all.extend(scenarios.into_iter().map(|scenario| (file.clone(), scenario)));
    }
    Ok(all)
}

/// What git prints, or nothing when it has no such commit or file.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
}

fn is_feature(file: &str) -> bool {
    file.starts_with(FEATURES) && file.ends_with(".feature")
}

/// The scenarios of `after` that `before` does not have just so.
fn touched(before: &str, after: &str) -> Vec<Scenario> {
    let mut before: Vec<Vec<String>> = read(before).into_iter().map(|scenario| scenario.is).collect();
    let mut after = read(after);
    after.retain(|scenario| match before.iter().position(|is| *is == scenario.is) {
        Some(same) => {
            before.swap_remove(same);
            false
        }
        None => true,
    });
    after
}

/// Each tag whose scenarios a script carries out, with the script, as `weft-features` lists them.
fn scripts(root: &Path) -> Result<Vec<(String, String)>> {
    let listed = std::fs::read_to_string(root.join(SCRIPTED))?;
    listed_scripts(&listed).ok_or_else(|| {
        format!(
            "{SCRIPTED} no longer lists its tags as `[(&str, &str); N] = [(\"tag\", \"script\"), ...];`, or not N \
             of them: read it in xtask/src/scenarios.rs as it is now"
        )
        .into()
    })
}

/// The pairs of the first list of them in `listed`; nothing when they are not as many as it says it has, so that one
/// written in a way not read here is never left out unsaid.
fn listed_scripts(listed: &str) -> Option<Vec<(String, String)>> {
    let (count, list) = listed.split_once("[(&str, &str); ")?.1.split_once("] = [")?;
    // Every second piece between quotes is a text.
    let texts: Vec<&str> = list.split_once("];")?.0.split('"').skip(1).step_by(2).collect();
    let (pairs, rest) = texts.as_chunks::<2>();
    let pairs: Vec<_> = pairs.iter().map(|[tag, script]| ((*tag).to_owned(), (*script).to_owned())).collect();
    (rest.is_empty() && pairs.len() == count.parse::<usize>().ok()?).then_some(pairs)
}

/// What runs a scenario of `file` with these tags, where that is neither `weft-features` nor the dashboard's tests.
fn elsewhere(file: &str, tags: &[String], scripts: &[(String, String)]) -> Option<String> {
    if tags.iter().any(|tag| tag == "pending") {
        return Some("nothing runs it yet, it is @pending".to_owned());
    }
    if file.starts_with("specs/features/site/") {
        return Some("Playwright runs it in web/site".to_owned());
    }
    let (_, script) = scripts.iter().find(|(tag, _)| tags.contains(tag))?;
    Some(format!("{script} carries it out"))
}

/// Whether Playwright runs a scenario with these tags: `weft-features` leaves it out by the same one.
fn in_a_browser(tags: &[String]) -> bool {
    tags.iter().any(|tag| tag == "browser")
}

#[cfg(test)]
#[path = "scenarios_tests.rs"]
mod tests;
