//! Static gate: every file outside `web/` that weft.sh uses runs its gate (`SITE_INPUTS`): what `web/site` names by a
//! relative path, and the control plane's code that answers its pages. A test of xtask's held this alone, and no change
//! to the site or the control plane ran it: a new import merged green, and failed somebody else's pull request (#1188).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::web::{SITE_INPUTS, reached};
use crate::scan::{strip_all_ts_comments, strip_comments_preserving_newlines};
use crate::web_graph::normal;

const CONFIG: &str = "web/site/playwright.config.ts";
const CONTROL_PLANE: &str = "bins/control-plane/src/";
/// Asks a tool for every other script, so its own `fetch` cannot say which, and it declares `answersOf`.
const ASKS_FOR_ALL: &str = "web/site/src/scripts/tool-answers.ts";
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
    problems.extend(half_said(files, &read));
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
    text.split(before).skip(1).filter_map(|rest| rest.split(ends_a_path).next()).collect()
}

fn ends_a_path(c: char) -> bool {
    c.is_whitespace() || "\"'`?$".contains(c)
}

/// The site's own code, of `files`.
fn site_code(files: &[String]) -> impl Iterator<Item = &String> {
    files.iter().filter(|file| {
        file.starts_with("web/site/") && [".ts", ".mjs", ".astro"].iter().any(|end| file.ends_with(end))
    })
}

/// The files outside `web/` that the site's pages, scripts and tests name by a relative path, each with one that does.
pub(super) fn read_by_the_site(
    files: &[String],
    read: impl Fn(&str) -> Option<String>,
) -> BTreeMap<String, String> {
    let there: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mut named = BTreeMap::new();
    for file in site_code(files) {
        let text = read(file).unwrap_or_default();
        for path in paths_after(&text, "\"../").into_iter().chain(paths_after(&text, "`../")) {
            let Some(path) = from_root(folder(file), &format!("../{path}")) else { continue };
            if !path.starts_with("web/") && there.contains(path.as_str()) {
                named.entry(path).or_insert_with(|| file.clone());
            }
        }
    }
    named
}

/// What is wrong with each relative path of the site's that may lead out of `web/` and is not said whole
/// (`"../../../docs/" + name`): `read_by_the_site` takes it for the folder before what is not known, which is no file.
fn half_said(files: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for file in site_code(files) {
        let text = read(file).unwrap_or_default();
        let leaves = |before| paths_after(&text, before).iter().any(|path| !stays_in_web(folder(file), path));
        // Few files name one out of `web/`, so few have their comments read out.
        if !leaves("\"../") && !leaves("`../") {
            continue;
        }
        let text = strip_all_ts_comments(&text);
        for quote in ['"', '`'] {
            for rest in text.split(&format!("{quote}../")).skip(1) {
                let (path, after) = rest.split_at(rest.find(ends_a_path).unwrap_or(rest.len()));
                let goes_on = after.starts_with("${")
                    || after.strip_prefix(quote).is_some_and(|more| more.trim_start().starts_with('+'));
                if goes_on && !stays_in_web(folder(file), path) {
                    problems.push(format!(
                        "{file}: names `../{path}` and more, and does not say which file that is, so nothing knows \
                         whether a change to it runs the site's gate: write the path whole"
                    ));
                }
            }
        }
    }
    problems
}

/// Whether `../` and `path`, the known start of a path in a file of the folder `dir`, is inside `web/`.
fn stays_in_web(dir: &str, path: &str) -> bool {
    let whole_folder = path.is_empty() || path.ends_with('/');
    from_root(dir, &format!("../{path}"))
        .is_some_and(|known| known.starts_with("web/") || (known == "web" && whole_folder))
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
        let (paths, unread) = asked(&strip_all_ts_comments(&read(script).unwrap_or_default()));
        if script != ASKS_FOR_ALL {
            problems.extend(unread.into_iter().map(|call| format!("{script}: {call}")));
        }
        for path in paths {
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

/// What `code`, a script of the site's, asks the control plane: the paths behind `/api/`, and what is wrong with each
/// call that does not say its own. A script asks a tool through `ASKS_FOR_ALL` alone: `answersOf<Answer>("vps-size", …)`
/// (decision 0211).
fn asked(code: &str) -> (Vec<String>, Vec<String>) {
    let (mut paths, mut unread) = (Vec::new(), Vec::new());
    for arguments in calls(code, "answersOf") {
        match one_string(arguments) {
            Some(tool) => paths.push(format!("tools/{tool}")),
            None => unread.push(
                "calls `answersOf`, and does not say which tool in double quotes, so nothing knows which code answers \
                 it: write the tool's name in the call"
                    .to_owned(),
            ),
        }
    }
    for arguments in calls(code, "fetch") {
        let Some((quote, asked)) = ['"', '`']
            .into_iter()
            .find_map(|quote| Some((quote, arguments.strip_prefix(quote)?.strip_prefix("/api/")?)))
        else {
            continue;
        };
        let end = asked.find(|c: char| c.is_whitespace() || "\"'`?".contains(c)).unwrap_or(asked.len());
        let (path, after) = asked.split_at(end);
        let whole = after.starts_with('?') || after.strip_prefix(quote).is_some_and(ends_an_argument);
        if path.contains("${") || !whole {
            unread.push(format!(
                "fetches `/api/{path}`, and does not say which path that is, so nothing knows which code answers it: \
                 write the path whole"
            ));
        } else {
            paths.push(path.to_owned());
        }
    }
    (paths, unread)
}

/// What stands behind the `(` of each call of `name` in `code`, its type arguments passed over. Nothing stands there
/// where those cannot be read, so the call is not taken for none. A tag behind the name (`one call</p>`, `call <b>us</b>`)
/// is the text of a page, and no call.
pub(crate) fn calls<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    code.match_indices(name).filter_map(move |(at, _)| {
        let rest = code.get(at + name.len()..)?.trim_start();
        let opened = |rest: &'a str| rest.trim_start().strip_prefix('(').map(str::trim_start);
        if rest.strip_prefix("</").is_some_and(|tag| !tag.starts_with(['*', '/'])) {
            None
        } else if rest.starts_with('<') {
            after_types(rest).map_or(Some(""), opened)
        } else {
            opened(rest)
        }
    })
}

/// What stands behind the type arguments `text` starts with. The `>` of a function's type (`() => Size`) closes none, nor
/// does one in a string. None where they do not end, or hold a comment, which may hold either.
fn after_types(text: &str) -> Option<&str> {
    let (mut open, mut before) = (0_usize, ' ');
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '<' => open += 1,
            '>' if before != '=' => open = open.saturating_sub(1),
            '"' | '\'' | '`' => {
                chars.find(|(_, end)| *end == c)?;
            }
            '/' | '*' if before == '/' => return None,
            _ => {}
        }
        if open == 0 {
            return text.get(at + 1..);
        }
        before = c;
    }
    None
}

/// The string in double quotes that is the whole first one of `arguments`.
fn one_string(arguments: &str) -> Option<&str> {
    let (string, rest) = arguments.strip_prefix('"')?.split_once('"')?;
    ends_an_argument(rest).then_some(string)
}

/// Whether nothing is added to the argument that `rest` stands behind.
fn ends_an_argument(rest: &str) -> bool {
    rest.trim_start().starts_with([',', ')'])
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
