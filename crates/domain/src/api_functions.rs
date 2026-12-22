//! Functions in `api/`, found as Vercel finds them with no configuration (decision 0135): each file under `api/` that a
//! runtime claims is a function at its own path, `api/users/[id].ts` answering `/api/users/42` with `id=42` in its
//! query. Weft runs the Node ones (`.js`, `.mjs`, `.ts`, `.tsx`) with its function host; Go, Python, Ruby and Rust
//! functions are named on the deploy and not run, as the PRD leaves them out of the first version.
//!
//! Vercel's rules, from its builder detection (`@vercel/fs-detectors`): a file in a folder, or with a name, that starts
//! with `.` or `_`, anything under `node_modules`, a `.d.ts` file and a Go `_test.go` file are not functions; two
//! functions whose paths read the same once each dynamic segment stands for anything (`api/[a].js` and `api/[b].js`,
//! `api/user.js` and `api/user.ts`) fail the deploy, as does a path that names one dynamic segment twice. Once a
//! project has functions, its `api/` folder and the files only the platform reads (`package.json`, the lockfiles,
//! `middleware.js`, `README.md`) are never served as files.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Where the agent writes Weft's function host beside a build: it runs a build output's functions and those in `api/`.
pub const FUNCTION_HOST: &str = ".weft/function-host.mjs";
/// Where the agent writes which file each function in `api/` is, for the function host to load it from.
pub const API_MANIFEST: &str = ".weft/api-functions.json";
/// The web process of a deploy whose functions are in `api/`: the function host, given the manifest.
pub const API_HOST_COMMAND: &str = "WEFT_API=.weft/api-functions.json exec node .weft/function-host.mjs";
/// The same, on Bun, for functions that ask for it (`bunVersion`, or `engines.bun`), as Vercel runs them (decision 0159).
pub const API_HOST_BUN_COMMAND: &str = "WEFT_API=.weft/api-functions.json exec bun .weft/function-host.mjs";
/// The web process of a deploy that serves a build output's functions: the function host, given their folder.
pub const OUTPUT_HOST_COMMAND: &str =
    "WEFT_FUNCTIONS=.vercel/output/functions exec node .weft/function-host.mjs";
/// The same, on Bun, for an output whose every function but its edge ones asks for Bun (`runtime: "bun1.x"`), as Vercel
/// runs them (decision 0159). Where some ask for Node, the host runs on Node and hands Bun's to a Bun beside it.
pub const OUTPUT_HOST_BUN_COMMAND: &str =
    "WEFT_FUNCTIONS=.vercel/output/functions exec bun .weft/function-host.mjs";

/// The language a function in `api/` is written in, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiRuntime {
    Node,
    Go,
    Python,
    Ruby,
    Rust,
}

impl ApiRuntime {
    /// The runtime that claims `file`, a path from the project's folder, if it is a function at all.
    pub fn of(file: &str) -> Option<Self> {
        let inside = file.strip_prefix("api/")?;
        let skipped = file.contains("/.") || file.contains("/_") || file.contains("/node_modules/");
        if skipped || inside.is_empty() || file.ends_with(".d.ts") {
            return None;
        }
        let (_, extension) = file.rsplit_once('.')?;
        match extension {
            "js" | "mjs" | "ts" | "tsx" => Some(Self::Node),
            "go" if !file.ends_with("_test.go") => Some(Self::Go),
            "py" => Some(Self::Python),
            "rb" => Some(Self::Ruby),
            "rs" => Some(Self::Rust),
            _ => None,
        }
    }

    /// Its name, as a person reads it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::Go => "Go",
            Self::Python => "Python",
            Self::Ruby => "Ruby",
            Self::Rust => "Rust",
        }
    }
}

/// One Node function in `api/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiFunction {
    /// Its path without its extension, which the router names it by: `api/hello`, `api/users/[id]`.
    pub name: String,
    /// Its file, from the project's folder: `api/hello.ts`.
    pub file: String,
}

/// A deploy's functions in `api/`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiFunctions {
    /// The Node functions Weft runs, in the order Vercel tries their routes: more segments first.
    pub functions: Vec<ApiFunction>,
    /// The extension of every function found, run or not (`js`, `py`): `/api/hello.js` is read as `/api/hello`.
    pub extensions: Vec<String>,
    /// Each function's time limit in seconds, where vercel.json's `functions` gives it one.
    #[serde(default)]
    pub time_limits: BTreeMap<String, u64>,
    /// The functions that stop as soon as their visitor leaves, where vercel.json's `functions` says so.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub cancels: BTreeSet<String>,
    /// The bytes a request to a function may carry, for each whose project says so (decision 0233).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub body_limits: BTreeMap<String, u64>,
    /// Whether a path under `/api` that no function takes goes to the app, not 404: beside Next.js, whose own API
    /// routes answer there, as Vercel leaves them (decision 0137).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rest_to_app: bool,
}

/// What `find` makes of a project's `api/` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub api: ApiFunctions,
    /// Functions in languages Weft does not run, by file.
    pub unrun: Vec<(String, ApiRuntime)>,
}

/// Paths two functions would both answer, which fail the deploy as they fail it on Vercel, in Vercel's words.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApiConflict {
    #[error(
        "The segment \"{segment}\" occurs more than one time in your path \"{file}\". Please make sure that every \
         segment in a path is unique."
    )]
    Segment { segment: String, file: String },
    #[error(
        "Two or more files have conflicting paths or names. Please make sure path segments and filenames, without \
         their extension, are unique. The path \"{file}\" has conflicts with {others}."
    )]
    Paths { file: String, others: String },
}

/// The functions among `files`, every file under the project's `api/` folder (as `api/...`, `node_modules` left
/// out); `None` when there are none.
pub fn find(files: &[String]) -> Result<Option<Found>, ApiConflict> {
    let mut sorted: Vec<&String> = files.iter().filter(|file| file.starts_with("api/")).collect();
    sorted.sort();
    // Vercel sorts every file by its number of segments, most first, then by how many dynamic segments end it, fewest
    // first: its routes are tried in that order.
    sorted.sort_by(|a, b| {
        let (count_a, count_b) = (a.split('/').count(), b.split('/').count());
        count_b.cmp(&count_a).then_with(|| trailing_dynamic(a).cmp(&trailing_dynamic(b)))
    });
    let (mut api, mut unrun, mut any) = (ApiFunctions::default(), Vec::new(), false);
    for file in &sorted {
        let Some(runtime) = ApiRuntime::of(file) else { continue };
        any = true;
        conflicts(file, &sorted)?;
        let (name, extension) = file.rsplit_once('.').unwrap_or((file, ""));
        if !api.extensions.iter().any(|known| known == extension) {
            api.extensions.push(extension.to_owned());
        }
        match runtime {
            ApiRuntime::Node => {
                api.functions.push(ApiFunction { name: name.to_owned(), file: (*file).clone() });
            }
            _ => unrun.push(((*file).clone(), runtime)),
        }
    }
    Ok(any.then_some(Found { api, unrun }))
}

/// The name of `segment` when it is dynamic, `[id]` or `[id].js`: `id`.
pub(crate) fn dynamic(segment: &str) -> Option<&str> {
    let stem = segment.rsplit_once('.').map_or(segment, |(stem, _)| stem);
    stem.strip_prefix('[').and_then(|rest| rest.strip_suffix(']'))
}

/// How many dynamic segments end `file`.
fn trailing_dynamic(file: &str) -> usize {
    file.split('/').fold(0, |count, segment| if dynamic(segment).is_some() { count + 1 } else { 0 })
}

/// `file` without its extension, every dynamic segment read as `1`: two functions that read the same collide.
fn absolute(file: &str) -> String {
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let joined = if dir.is_empty() { stem.to_owned() } else { format!("{dir}/{stem}") };
    joined
        .split('/')
        .map(|part| if dynamic(part).is_some() { "1" } else { part })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `a` and `b` would answer the same paths: equal up to a dynamic segment, where each names it differently.
fn partially_matches(a: &str, b: &str) -> bool {
    let (parts_a, parts_b): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
    let (long, short) = if parts_a.len() > parts_b.len() { (parts_a, parts_b) } else { (parts_b, parts_a) };
    for (segment_short, segment_long) in short.iter().zip(&long) {
        let (name_long, name_short) = (dynamic(segment_long), dynamic(segment_short));
        if segment_short != segment_long && (name_long.is_none() || name_short.is_none()) {
            return false;
        }
        if name_long != name_short {
            return true;
        }
    }
    false
}

fn conflicts(file: &str, files: &[&String]) -> Result<(), ApiConflict> {
    let mut seen: Vec<&str> = Vec::new();
    for name in file.split('/').filter_map(dynamic) {
        if seen.contains(&name) {
            return Err(ApiConflict::Segment { segment: name.to_owned(), file: file.to_owned() });
        }
        seen.push(name);
    }
    let own = absolute(file);
    let others: Vec<String> = files
        .iter()
        .filter(|other| other.as_str() != file)
        .filter(|other| absolute(other) == own || partially_matches(file, other))
        .map(|other| format!("\"{other}\""))
        .collect();
    if others.is_empty() {
        return Ok(());
    }
    let others = match others.split_last() {
        Some((last, rest)) if rest.len() >= 2 => format!("{}, and {last}", rest.join(", ")),
        _ => others.join(" and "),
    };
    Err(ApiConflict::Paths { file: file.to_owned(), others })
}

/// Whether `path`, from the project's folder, is one only the platform reads once a project has functions: never
/// served as a file then (Vercel's `VERCEL_PLATFORM_FILES`).
pub fn platform_file(path: &str) -> bool {
    const FILES: [&str; 10] = [
        "middleware.js",
        "middleware.ts",
        "package.json",
        "package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "bun.lock",
        "bun.lockb",
        ".gitignore",
        "README.md",
    ];
    let path = path.trim_start_matches('/');
    let first = path.split('/').next().unwrap_or_default();
    first == "api" || first == "node_modules" || FILES.contains(&path)
}

#[cfg(test)]
#[path = "api_functions_tests.rs"]
mod tests;
