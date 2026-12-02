//! Vercel's Build Output API v3 (`.vercel/output`), as a deployment Weft serves (decision 0023): the routes
//! in `config.json`, evaluated as Vercel does for the parts frameworks emit, and the functions they lead to.
//!
//! Routes run in order, in phases a `{"handle": ...}` starts. A matching route adds its headers, redirects
//! (`status` with a `Location`), or rewrites the path to its `dest` (with `$1` and `$name` filled from the
//! match), and ends its phase unless it says `continue`. After the routes before any `handle`, a file at the
//! path is served if there is one (with the headers of the `hit` routes); otherwise the later phases run, and
//! a file is looked for again after each destination. A destination naming a function sends the request,
//! with its original path, to that function. `error` routes are not followed yet.

use serde::{Deserialize, Serialize};

/// One entry of `config.json`'s `routes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputRoute {
    /// `{"handle": "filesystem"}` and the like: where a phase starts.
    Phase(String),
    Route(RouteEntry),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteEntry {
    pub src: String,
    pub dest: Option<String>,
    pub headers: Vec<(String, String)>,
    pub status: Option<u16>,
    /// Upper case; empty for every method.
    pub methods: Vec<String>,
    pub continue_after: bool,
}

/// What `.vercel/output` holds that the router acts on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildOutput {
    pub routes: Vec<OutputRoute>,
    /// Functions by path, as `functions/<path>.func` names them: `fn`, `api/hello`.
    pub functions: Vec<String>,
    /// `config.json`'s `overrides`: a file served at another path, or with another content type.
    #[serde(default)]
    pub overrides: Vec<FileOverride>,
}

/// One of `overrides`: `about.html` served at `about`, say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOverride {
    /// The file under `static/`, without a leading slash.
    pub file: String,
    /// The path it is served at instead, without a leading slash.
    pub path: Option<String>,
    pub content_type: Option<String>,
}

/// Where a request ends up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputOutcome {
    Redirect {
        location: String,
        status: u16,
    },
    /// A file under `static/`, by its path.
    Static(String),
    /// A function, given the request's own path and query.
    Function(String),
    Status(u16),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputResolution {
    pub outcome: OutputOutcome,
    pub headers: Vec<(String, String)>,
}

/// Which part of the routing a route belongs to, by the `handle` before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Before any `handle`: run first, then the filesystem is checked.
    Main,
    /// Only on a filesystem hit: their headers are added to the file's.
    Hit,
    /// Error pages: not followed yet; the build's `404.html` answers a miss.
    Error,
    /// `filesystem`, `miss`, `rewrite`, `resource`: run in order after a miss, the filesystem checked after
    /// each destination.
    Miss,
}

impl Phase {
    fn named(handle: &str) -> Self {
        match handle {
            "hit" => Self::Hit,
            "error" => Self::Error,
            _ => Self::Miss,
        }
    }
}

struct Compiled {
    /// Counts `handle`s: a route that does not `continue` ends its own phase only.
    index: usize,
    phase: Phase,
    pattern: regex_lite::Regex,
    entry: RouteEntry,
}

impl Compiled {
    fn allows(&self, method: &str) -> bool {
        self.entry.methods.is_empty() || self.entry.methods.iter().any(|m| m == method)
    }
}

/// The routes, compiled once per deployment.
pub struct OutputRoutes {
    routes: Vec<Compiled>,
    functions: Vec<String>,
    overrides: Vec<FileOverride>,
}

impl std::fmt::Debug for OutputRoutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputRoutes").field("routes", &self.routes.len()).finish_non_exhaustive()
    }
}

/// `src` as a whole-path pattern: Vercel matches it against the whole path.
fn anchored(src: &str) -> String {
    let start = if src.starts_with('^') { "" } else { "^" };
    let end = if src.ends_with('$') { "" } else { "$" };
    format!("{start}{src}{end}")
}

/// `dest` with `$1`… and `$name` from `captures`.
fn fill(dest: &str, captures: &regex_lite::Captures<'_>, pattern: &regex_lite::Regex) -> String {
    let mut out = dest.to_owned();
    for name in pattern.capture_names().flatten() {
        let value = captures.name(name).map_or("", |m| m.as_str());
        out = out.replace(&format!("${name}"), value);
    }
    for i in (1..captures.len()).rev() {
        let value = captures.get(i).map_or("", |m| m.as_str());
        out = out.replace(&format!("${i}"), value);
    }
    out
}

impl BuildOutput {
    /// Compiles every route; a source the router cannot read is left out, and named in the error list.
    pub fn compile(&self) -> (OutputRoutes, Vec<String>) {
        let (mut index, mut phase, mut routes, mut skipped) = (0, Phase::Main, Vec::new(), Vec::new());
        for route in &self.routes {
            match route {
                OutputRoute::Phase(handle) => (index, phase) = (index + 1, Phase::named(handle)),
                OutputRoute::Route(entry) => match regex_lite::Regex::new(&anchored(&entry.src)) {
                    Ok(pattern) => routes.push(Compiled { index, phase, pattern, entry: entry.clone() }),
                    Err(error) => skipped.push(format!("{}: {error}", entry.src)),
                },
            }
        }
        let overrides = self.overrides.clone();
        (OutputRoutes { routes, functions: self.functions.clone(), overrides }, skipped)
    }
}

impl OutputRoutes {
    fn function(&self, dest: &str) -> Option<String> {
        let name = dest.split('?').next().unwrap_or(dest).trim_start_matches('/');
        self.functions.iter().find(|f| *f == name).cloned()
    }

    /// Where `path`, asked for with `method`, ends up; `exists` says whether `static/` has a file there.
    pub fn resolve(&self, method: &str, path: &str, exists: impl Fn(&str) -> bool) -> OutputResolution {
        let (mut headers, mut current) = (Vec::new(), path.to_owned());
        let (mut stopped_in, mut checked) = (None, false);
        for route in &self.routes {
            if route.phase != Phase::Main && !checked {
                checked = true;
                if let Some(found) = self.found(&current, &exists) {
                    return self.hit(found, method, &current, headers);
                }
            }
            let skipped = matches!(route.phase, Phase::Hit | Phase::Error) || stopped_in == Some(route.index);
            if skipped || !route.allows(method) {
                continue;
            }
            let Some(captures) = route.pattern.captures(&current) else { continue };
            headers.extend(route.entry.headers.iter().cloned());
            if let Some(outcome) = ends(route, &captures) {
                return OutputResolution { outcome, headers };
            }
            if let Some(dest) = &route.entry.dest {
                let dest = fill(dest, &captures, &route.pattern);
                if let Some(function) = self.function(&dest) {
                    return OutputResolution { outcome: OutputOutcome::Function(function), headers };
                }
                current = dest.split('?').next().unwrap_or(&dest).to_owned();
                if let Some(found) = self.found(&current, &exists).filter(|_| checked) {
                    return self.hit(found, method, &current, headers);
                }
            }
            if !route.entry.continue_after {
                stopped_in = Some(route.index);
            }
        }
        match self.found(&current, &exists).filter(|_| !checked) {
            Some(found) => self.hit(found, method, &current, headers),
            None => OutputResolution { outcome: OutputOutcome::NotFound, headers },
        }
    }

    /// A file found: with the headers of the `hit` routes that match its path.
    fn hit(
        &self,
        found: OutputOutcome,
        method: &str,
        path: &str,
        mut headers: Vec<(String, String)>,
    ) -> OutputResolution {
        let hits = self.routes.iter().filter(|r| r.phase == Phase::Hit && r.allows(method));
        for route in hits.filter(|r| r.pattern.is_match(path)) {
            headers.extend(route.entry.headers.iter().cloned());
        }
        OutputResolution { outcome: found, headers }
    }

    /// The file for `path` under `static/`: the one an override serves there, itself, or its `index.html`.
    /// A file an override moves is not served at its own path. A trailing slash is not part of the path
    /// here, as on Vercel: SvelteKit rewrites `/about` to `/about/` for its `about` override to be found.
    fn found(&self, path: &str, exists: &impl Fn(&str) -> bool) -> Option<OutputOutcome> {
        let wanted = path.trim_matches('/');
        let overridden = self.overrides.iter().find(|o| o.path.as_deref() == Some(wanted));
        if let Some(file) = overridden.map(|o| format!("/{}", o.file)).filter(|file| exists(file)) {
            return Some(OutputOutcome::Static(file));
        }
        let moved = |file: &str| {
            let file = file.trim_start_matches('/');
            self.overrides.iter().any(|o| o.file == file && o.path.is_some())
        };
        let index = format!("{}/index.html", path.trim_end_matches('/'));
        [path.to_owned(), index]
            .into_iter()
            .find(|file| exists(file) && !moved(file))
            .map(OutputOutcome::Static)
    }

    /// The content type an override gives `file` (a path under `static/`).
    pub fn content_type(&self, file: &str) -> Option<&str> {
        let file = file.trim_start_matches('/');
        self.overrides.iter().find(|o| o.file == file).and_then(|o| o.content_type.as_deref())
    }
}

/// What a matching route ends on by itself: a redirect, or a status with no destination.
fn ends(route: &Compiled, captures: &regex_lite::Captures<'_>) -> Option<OutputOutcome> {
    let status = route.entry.status?;
    let location = route.entry.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location"));
    if let Some((_, location)) = location {
        let location = fill(location, captures, &route.pattern);
        return Some(OutputOutcome::Redirect { location, status });
    }
    route.entry.dest.is_none().then_some(OutputOutcome::Status(status))
}

#[cfg(test)]
#[path = "build_output_tests.rs"]
mod tests;
