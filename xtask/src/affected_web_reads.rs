//! Static gate: every file outside `web/` that weft.sh uses runs its gate (`SITE_INPUTS`): what `web/site` names by a
//! relative path, and the control plane's code that answers its pages. A test of xtask's held this alone, and no change
//! to the site or the control plane ran it: a new import merged green, and failed somebody else's pull request (#1188).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::web::{SITE_INPUTS, reached};
use crate::scan::strip_comments_preserving_newlines;
use crate::web_graph::normal;

const CONFIG: &str = "web/site/playwright.config.ts";
const CONTROL_PLANE: &str = "bins/control-plane/src/";
const LIST: &str = "add it to `SITE_INPUTS` in xtask/src/affected_web.rs";

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    problems(files, &SITE_INPUTS, |file| std::fs::read_to_string(root.join(file)).ok())
}

/// What is wrong when `inputs` run the site's gate, of `files` whose texts `read` gives.
fn problems(files: &[String], inputs: &[&str], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let forgotten = |file: &str| !reached(file, inputs);
    let mut problems: Vec<String> = read_by_the_site(files, &read)
        .into_iter()
        .filter(|(file, _)| forgotten(file))
        .map(|(file, by)| {
            format!("{file}: {by} names it, and a change to it alone does not run the site's gate: {LIST}")
        })
        .collect();
    let (answers, unread) = answers_the_site(files, &read);
    problems.extend(answers.into_iter().filter(|file| forgotten(file)).map(|file| {
        format!(
            "{file}: weft.sh's pages get their answers from it, and a change to it alone does not run the site's \
             gate: {LIST}"
        )
    }));
    problems.extend(unread);
    problems
}

/// `path`, as a file in the folder `dir` writes it (`../../tools/x.mjs`), from the repository's root; `None` when it
/// leaves the repository.
pub(super) fn from_root(dir: &str, path: &str) -> Option<String> {
    normal(&Path::new(dir).join(path))
}

pub(super) fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// What stands in `text` after each `before`, up to the first character no path here holds.
pub(super) fn paths_after<'a>(text: &'a str, before: &str) -> Vec<&'a str> {
    let ends = |c: char| c.is_whitespace() || "\"'`?$".contains(c);
    text.split(before).skip(1).filter_map(|rest| rest.split(ends).next()).collect()
}

/// The files outside `web/` that the site's pages, scripts and tests name by a relative path, each with one that does.
pub(super) fn read_by_the_site(
    files: &[String],
    read: impl Fn(&str) -> Option<String>,
) -> BTreeMap<String, String> {
    let there: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let code = |file: &&String| {
        file.starts_with("web/site/") && [".ts", ".mjs", ".astro"].iter().any(|end| file.ends_with(end))
    };
    let mut named = BTreeMap::new();
    for file in files.iter().filter(code) {
        let text = read(file).unwrap_or_default();
        for path in paths_after(&text, "\"../") {
            let Some(path) = from_root(folder(file), &format!("../{path}")) else { continue };
            if !path.starts_with("web/") && there.contains(path.as_str()) {
                named.entry(path).or_insert_with(|| file.clone());
            }
        }
    }
    named
}

/// The control plane's code that answers the site's pages, which the site's gate starts it for: the files beside the one
/// that names the paths they ask (`"/api/tools/vps-size"`), and the adapters those hand their answer on from. And
/// what keeps this from finding it.
pub(super) fn answers_the_site(
    files: &[String],
    read: impl Fn(&str) -> Option<String>,
) -> (BTreeSet<String>, Vec<String>) {
    let (mut answers, mut problems) = (BTreeSet::new(), Vec::new());
    let started = read(CONFIG).unwrap_or_default();
    let started = paths_after(&started, "target/debug/");
    if started != ["weft-control-plane"] {
        problems.push(format!(
            "{CONFIG}: starts {started:?} from target/debug/, not weft-control-plane alone: teach `answers_the_site` in \
             xtask/src/affected_web_reads.rs where the code is that answers the site"
        ));
        return (answers, problems);
    }
    let code: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.starts_with(CONTROL_PLANE) && file.ends_with(".rs"))
        .filter(|file| !file.ends_with("tests.rs"))
        .filter_map(|file| Some((file.as_str(), read(file)?)))
        .collect();
    let mut folders = BTreeSet::new();
    for script in files.iter().filter(|file| file.starts_with("web/site/src/")) {
        let text = read(script).unwrap_or_default();
        let fetched = paths_after(&text, "fetch(\"/api/").into_iter().map(str::to_owned);
        for path in fetched.chain(tools_asked(&text).map(|tool| format!("tools/{tool}"))) {
            let path = format!("\"/api/{path}\"");
            match code.iter().find(|(_, text)| names(text, &path)) {
                Some((route, _)) => {
                    folders.insert(folder(route));
                }
                None => problems
                    .push(format!("{script}: fetches {path}, which no file of the control plane names")),
            }
        }
    }
    for (file, text) in code.iter().filter(|(file, _)| folders.contains(folder(file))) {
        answers.insert((*file).to_owned());
        for name in adapters(text) {
            let lib = format!("crates/adapters/{}/src/lib.rs", name.replace('_', "-"));
            if files.contains(&lib) {
                answers.insert(lib);
            } else {
                problems.push(format!("{file}: uses weft_adapter_{name}, and there is no {lib}"));
            }
        }
    }
    (answers, problems)
}

/// The tools that `text` asks through `web/site/src/scripts/tool-answers.ts`: `vps-size` of
/// `answersOf<StackAnswer>("vps-size", …)`, the only way a script of the site may ask one (decision 0211).
fn tools_asked(text: &str) -> impl Iterator<Item = &str> {
    text.split("answersOf<").skip(1).filter_map(|call| {
        let (_, asked) = call.split_once(">(")?;
        asked.trim_start().strip_prefix('"')?.split('"').next()
    })
}

/// Whether the code of `text` holds the string `path`, quotes and all. Few files do, so few have their comments read out.
fn names(text: &str, path: &str) -> bool {
    text.contains(path) && strip_comments_preserving_newlines(text).contains(path)
}

/// The adapters that `text` uses, but for PostHog's, which counts a call and answers nothing.
fn adapters(text: &str) -> BTreeSet<String> {
    strip_comments_preserving_newlines(text)
        .lines()
        .filter_map(|line| line.strip_prefix("use weft_adapter_")?.split([':', ';', ' ']).next())
        .filter(|name| *name != "posthog")
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "affected_web_reads_tests.rs"]
mod tests;
