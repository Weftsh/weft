//! What each area of the walk covers, as the comment at the top of its own file says it (`tools/walk/areas/*.mjs`):
//!
//! ```text
//! // Core: <why a change nobody placed walks it>
//! // Covers: crates/*/src/firewall bins/router/src/{limiter,peers}
//! ```
//!
//! A path is a folder or a file from the repository's root, and what is named after it: `src/tls` is `tls.rs`,
//! `tls_dns.rs` and all of `tls/`, and not `tlsa.rs`. A `*` is any one folder, and `{a,b}` is
//! `a` and `b`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Result;
use crate::scan::strip_all_ts_comments;

#[path = "walk_areas_projects.rs"]
mod projects;
#[path = "walk_areas_status.rs"]
mod status;

pub(crate) const AREAS: &str = "tools/walk/areas/";

#[derive(Debug)]
pub(crate) struct Area {
    pub(crate) name: String,
    pub(crate) covers: Vec<String>,
    /// Why it is walked for what no area covers; `None` for an area that is not.
    pub(crate) core: Option<String>,
    /// The servers it starts, by the names its text gives them.
    servers: BTreeSet<String>,
    /// The projects it makes, the same way.
    projects: BTreeSet<String>,
    /// Whether it looks for a status line on a whole page, where what the UI SDK announces is one too.
    asks_the_whole_page: bool,
}

impl Area {
    pub(crate) fn read(name: &str, text: &str) -> Self {
        let code = strip_all_ts_comments(text);
        let head = || text.lines().map_while(|line| line.strip_prefix("//")).map(str::trim);
        let covers = head().filter_map(|line| line.strip_prefix("Covers:")).flat_map(str::split_whitespace);
        Self {
            name: name.to_owned(),
            covers: covers.flat_map(each).collect(),
            core: head().find_map(|line| line.strip_prefix("Core:")).map(|why| why.trim().to_owned()),
            servers: servers(&code),
            projects: projects::projects(&code),
            asks_the_whole_page: status::asks_the_whole_page(&code),
        }
    }

    pub(crate) fn covers(&self, file: &str) -> bool {
        self.covers.iter().any(|path| reaches(path, file))
    }
}

/// The area whose file this is.
pub(crate) fn named(file: &str) -> Option<&str> {
    file.strip_prefix(AREAS)?.strip_suffix(".mjs")
}

pub(crate) fn read_all(root: &Path, files: &[String]) -> Result<Vec<Area>> {
    let mut areas = Vec::new();
    for (file, name) in files.iter().filter_map(|file| Some((file, named(file)?))) {
        // One removed and not yet committed is still among git's files.
        let path = root.join(file);
        if path.exists() {
            let text = std::fs::read_to_string(path).map_err(|why| format!("{file}: {why}"))?;
            areas.push(Area::read(name, &text));
        }
    }
    areas.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(areas)
}

/// What is given a name in quotes, any of the three a script takes, and an address beside it:
/// `{ name: "e", address: "127.0.0.47" }`, or `at:` as `furnish` has it. One named as it runs is held by the guard in
/// `tools/walk/team.mjs` alone.
fn servers(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for object in objects(text) {
        let name = field(&object, "name").and_then(projects::literal);
        let placed = field(&object, "address").or_else(|| field(&object, "at")).is_some();
        if let Some(name) = name.filter(|name| placed && !name.contains("${")) {
            found.insert(name.to_owned());
        }
    }
    found
}

/// What `object`, one of `objects`, gives `key`.
fn field<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    object.split(',').find_map(|part| part.trim().strip_prefix(key)?.strip_prefix(':')).map(str::trim)
}

/// The text of every `{...}`, and of what is around them, each with only the `{` of the ones inside it.
fn objects(text: &str) -> Vec<String> {
    let (mut closed, mut open) = (Vec::new(), vec![String::new()]);
    for part in text.split_inclusive(['{', '}']) {
        open.last_mut().into_iter().for_each(|object| object.push_str(part.trim_end_matches('}')));
        if part.ends_with('{') {
            open.push(String::new());
        } else if part.ends_with('}') {
            closed.extend(open.pop());
        }
    }
    closed.extend(open);
    closed
}

/// The paths that one written with `{a,b}` stands for.
fn each(path: &str) -> Vec<String> {
    match path.split_once('{').and_then(|(before, rest)| Some((before, rest.split_once('}')?))) {
        Some((before, (names, after))) => {
            names.split(',').map(|name| format!("{before}{name}{after}")).collect()
        }
        None => vec![path.to_owned()],
    }
}

/// What every file that `path` reaches starts with. Most files are nowhere near most paths, and every one is asked about
/// each, so this is asked first.
fn literal(path: &str) -> &str {
    path.split('*').next().unwrap_or_default().trim_end_matches('/')
}

fn reaches(path: &str, file: &str) -> bool {
    if !file.starts_with(literal(path)) {
        return false;
    }
    let mut parts = file.split('/');
    let mut names = path.trim_end_matches('/').split('/').peekable();
    while let Some(name) = names.next() {
        let Some(part) = parts.next() else { return false };
        let after = |rest: &str| rest.is_empty() || rest.starts_with(['.', '_', '-']);
        let named_after = names.peek().is_none() && part.strip_prefix(name).is_some_and(after);
        if name.is_empty() || !(name == "*" || name == part || named_after) {
            return false;
        }
    }
    true
}

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let there: Vec<&String> = files.iter().filter(|file| root.join(file).exists()).collect();
    match read_all(root, files) {
        Ok(areas) => problems(&areas, &there),
        Err(why) => vec![why.to_string()],
    }
}

fn problems(areas: &[Area], files: &[&String]) -> Vec<String> {
    let mut found = Vec::new();
    let (mut named_by, mut made_by) = (BTreeMap::new(), BTreeMap::new());
    for Area { name, covers, core, servers, projects, asks_the_whole_page } in areas {
        for server in servers {
            let first = named_by.entry(server).or_insert(name);
            if *first != name {
                found.push(format!(
                    "{AREAS}{first}.mjs and {AREAS}{name}.mjs both call a server `{server}`: a walk's areas \
                     share one machine, and a server's folder has its name, so give one of them another"
                ));
            }
        }
        for project in projects {
            let first = made_by.entry(project).or_insert(name);
            if *first != name {
                found.push(format!(
                    "{AREAS}{first}.mjs and {AREAS}{name}.mjs both make a project `{project}`: a walk's areas share \
                     a team, and one folder of repositories, so give one of them another name"
                ));
            }
        }
        if *asks_the_whole_page {
            found.push(format!(
                "{AREAS}{name}.mjs looks for a status line on a whole page, where what the UI SDK announces to a \
                 screen reader is one too: take it from `statusLines(page)` of tools/walk/browser.mjs"
            ));
        }
        if covers.is_empty() {
            found.push(format!(
                "{AREAS}{name}.mjs names no path it covers: say it at its top, `// Covers: <path>...` \
                 (xtask/src/walk_areas.rs), or `tools/walk.sh changed` never walks it"
            ));
        }
        let nowhere = |path: &&String| {
            let near = literal(path);
            !files.iter().any(|file| file.starts_with(near) && reaches(path, file))
        };
        for path in covers.iter().filter(nowhere) {
            found.push(format!(
                "{AREAS}{name}.mjs covers {path}, which does not exist: name what took its place"
            ));
        }
        if core.as_ref().is_some_and(String::is_empty) {
            found.push(format!("{AREAS}{name}.mjs says `// Core:` and not why"));
        }
    }
    if areas.iter().all(|area| area.core.is_none()) {
        found.push(format!(
            "no area in {AREAS} says `// Core: <why>`: a change that none covers would walk nothing"
        ));
    }
    found
}

#[cfg(test)]
#[path = "walk_areas_tests.rs"]
mod tests;
