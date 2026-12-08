//! Vercel's Build Output API v3 (`.vercel/output`), as a deployment Weft serves (decision 0023): the routes
//! in `config.json`, evaluated as Vercel does for the parts frameworks emit, and the functions they lead to.
//!
//! Routes run in order, in phases a `{"handle": ...}` starts. A matching route adds its headers, redirects
//! (`status` with a `Location`), or rewrites the path to its `dest` (with `$1` and `$name` filled from the
//! match), and ends its phase unless it says `continue`. After the routes before any `handle`, a file at the
//! path is served if there is one (with the headers of the `hit` routes); otherwise the later phases run, and
//! a file is looked for again after each destination. A destination naming a function sends the request,
//! with its original path, to that function, and so does a path a function is at, as Vercel's filesystem step finds it
//! (decision 0147). Where nothing answers, the first `error` route that matches names the page to answer with, and
//! its status (Gatsby's builder names `404.html`); with none, the router answers with the build's `404.html`.
//!
//! A route naming the build's middleware (`middlewarePath`, as Next.js writes it) stops the walk: the router
//! calls that function with the request, and goes on (`OutputRoutes::resume`) from the route after it, at
//! the path the middleware rewrote to if it did, unless the middleware answered the request itself.
//!
//! Sources are JavaScript regular expressions, look-around included, as Vercel reads them (decision 0049). One
//! the router cannot read is left out, and named on the deploy; but a middleware route it cannot read matches
//! every path, so a page its middleware may guard is never served without it.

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
    /// The function to call before going on (`middlewarePath`): the build's middleware.
    #[serde(default)]
    pub middleware: Option<String>,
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
    /// Each function's time limit in seconds, where it has one: its `.vc-config.json`'s `maxDuration`, or the
    /// project's `functions` rule's (`function_limits.rs`).
    #[serde(default)]
    pub time_limits: std::collections::BTreeMap<String, u64>,
    /// The functions with a `.prerender-config.json`, by path, whose answers the router keeps (decision 0148).
    #[serde(default)]
    pub prerenders: std::collections::BTreeMap<String, crate::Prerender>,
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
    /// Nothing answered, and an `error` route names this file under `static/` to answer with, with `status`.
    ErrorPage {
        file: String,
        status: u16,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputResolution {
    pub outcome: OutputOutcome,
    pub headers: Vec<(String, String)>,
}

/// Where a walk through the routes stands: the route it goes on from, and what the routes before it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Walk {
    next: usize,
    headers: Vec<(String, String)>,
    current: String,
    stopped_in: Option<usize>,
    checked: bool,
}

/// How far a walk got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputStep {
    Done(OutputResolution),
    /// A route asks for the build's middleware: call `function` with the request as it is, then `resume`.
    Middleware {
        function: String,
        walk: Walk,
    },
}

/// Which part of the routing a route belongs to, by the `handle` before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Before any `handle`: run first, then the filesystem is checked.
    Main,
    /// Only on a filesystem hit: their headers are added to the file's.
    Hit,
    /// Error pages: the first that matches a path nothing answered names the file to answer with.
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
    /// `None` for a middleware route whose source could not be read: it matches every path.
    pattern: Option<fancy_regex::Regex>,
    entry: RouteEntry,
}

/// Whether a route matches a path, and what it captured.
enum Matched<'t> {
    No,
    Captured(fancy_regex::Captures<'t, str>),
    /// A middleware route whose source could not be read, or that gave up on this path.
    Everything,
}

impl Compiled {
    fn matched<'t>(&self, path: &'t str) -> Matched<'t> {
        let Some(pattern) = &self.pattern else { return Matched::Everything };
        match pattern.captures(path) {
            Ok(Some(captures)) => Matched::Captured(captures),
            // It backtracked past its limit on a path a visitor chose: middleware runs, any other route is passed.
            Err(_) if self.entry.middleware.is_some() => Matched::Everything,
            Ok(None) | Err(_) => Matched::No,
        }
    }

    fn allows(&self, method: &str) -> bool {
        self.entry.methods.is_empty() || self.entry.methods.iter().any(|m| m == method)
    }
}

/// The routes, compiled once per deployment.
pub struct OutputRoutes {
    routes: Vec<Compiled>,
    functions: Vec<String>,
    overrides: Vec<FileOverride>,
    prerenders: std::collections::BTreeMap<String, crate::Prerender>,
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

/// `dest` with `$1`… and `$name` from what `route` captured.
fn fill(dest: &str, captures: &fancy_regex::Captures<'_, str>, route: &Compiled) -> String {
    let mut out = dest.to_owned();
    for name in route.pattern.iter().flat_map(|pattern| pattern.capture_names().flatten()) {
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
    /// Compiles every route. A source the router cannot read is named in the error list and left out, unless
    /// it names middleware: then it matches every path, so the middleware is never stepped around.
    pub fn compile(&self) -> (OutputRoutes, Vec<String>) {
        let (mut index, mut phase, mut routes, mut skipped) = (0, Phase::Main, Vec::new(), Vec::new());
        for route in &self.routes {
            match route {
                OutputRoute::Phase(handle) => (index, phase) = (index + 1, Phase::named(handle)),
                OutputRoute::Route(entry) => {
                    let pattern = fancy_regex::Regex::new(&anchored(&entry.src));
                    if let Err(error) = &pattern {
                        let error = error.to_string();
                        let why = error.lines().last().unwrap_or("not a pattern it reads").trim();
                        let middleware = if entry.middleware.is_some() {
                            ", so its middleware runs on every path"
                        } else {
                            ""
                        };
                        skipped.push(format!("`{}` ({why}){middleware}", entry.src));
                    }
                    if pattern.is_ok() || entry.middleware.is_some() {
                        let entry = entry.clone();
                        routes.push(Compiled { index, phase, pattern: pattern.ok(), entry });
                    }
                }
            }
        }
        let overrides = self.overrides.clone();
        let prerenders = self.prerenders.clone();
        (OutputRoutes { routes, functions: self.functions.clone(), overrides, prerenders }, skipped)
    }
}

impl OutputRoutes {
    /// The prerender config of the function `name`, if its answers are kept (decision 0148).
    #[must_use]
    pub fn prerender(&self, name: &str) -> Option<&crate::Prerender> {
        self.prerenders.get(name)
    }

    /// The functions whose prerender configs share `group`, but `name`.
    pub fn grouped_with<'a>(&'a self, name: &'a str, group: u64) -> impl Iterator<Item = &'a str> + 'a {
        self.prerenders
            .iter()
            .filter(move |(other, p)| *other != name && p.group == Some(group))
            .map(|(n, _)| n.as_str())
    }

    /// The function `dest` names. The root's is `index`, as `static/index.html` is the root's file: SvelteKit's Vercel
    /// adapter writes a root it renders on request as `functions/index.func` and routes `/` to `dest: "/"`.
    fn function(&self, dest: &str) -> Option<String> {
        let path = dest.split('?').next().unwrap_or(dest).trim_start_matches('/');
        let name = if path.is_empty() { "index" } else { path };
        self.functions.iter().find(|f| *f == name).cloned()
    }

    /// Where `path`, asked for with `method`, ends up; `exists` says whether `static/` has a file there. A
    /// route naming middleware is passed by as if the middleware said to go on: `begin` calls it.
    pub fn resolve(&self, method: &str, path: &str, exists: impl Fn(&str) -> bool) -> OutputResolution {
        let mut step = self.begin(method, path, &exists);
        loop {
            match step {
                OutputStep::Done(resolution) => return resolution,
                OutputStep::Middleware { walk, .. } => step = self.resume(walk, method, None, &exists),
            }
        }
    }

    /// Walks the routes for `path`, asked for with `method`, until it ends up somewhere or a route asks for
    /// the build's middleware.
    pub fn begin(&self, method: &str, path: &str, exists: impl Fn(&str) -> bool) -> OutputStep {
        let walk =
            Walk { next: 0, headers: Vec::new(), current: path.to_owned(), stopped_in: None, checked: false };
        self.walk(walk, method, &exists)
    }

    /// Goes on from where the middleware was called, at the path it rewrote to (its query left off) if it did.
    pub fn resume(
        &self,
        mut walk: Walk,
        method: &str,
        rewrite: Option<&str>,
        exists: impl Fn(&str) -> bool,
    ) -> OutputStep {
        if let Some(path) = rewrite {
            walk.current = path.split('?').next().unwrap_or(path).to_owned();
        }
        self.walk(walk, method, &exists)
    }

    fn walk(&self, mut walk: Walk, method: &str, exists: &impl Fn(&str) -> bool) -> OutputStep {
        let done = |resolution| OutputStep::Done(resolution);
        while let Some(route) = self.routes.get(walk.next) {
            walk.next += 1;
            if route.phase != Phase::Main && !walk.checked {
                walk.checked = true;
                if let Some(found) = self.found(&walk.current, exists) {
                    return done(self.hit(found, method, &walk.current, walk.headers));
                }
            }
            let stopped = walk.stopped_in == Some(route.index);
            if matches!(route.phase, Phase::Hit | Phase::Error) || stopped || !route.allows(method) {
                continue;
            }
            let captures = match route.matched(&walk.current) {
                Matched::No => continue,
                Matched::Captured(captures) => Some(captures),
                Matched::Everything => None,
            };
            walk.headers.extend(filled_headers(route, captures.as_ref()));
            if !route.entry.continue_after {
                walk.stopped_in = Some(route.index);
            }
            if let Some(function) = &route.entry.middleware {
                return OutputStep::Middleware { function: function.clone(), walk };
            }
            // Only a middleware route matches with nothing captured, and it has gone to its middleware.
            let Some(captures) = captures else { continue };
            if let Some(outcome) = ends(route, &captures) {
                return done(OutputResolution { outcome, headers: walk.headers });
            }
            if let Some(dest) = &route.entry.dest {
                let dest = fill(dest, &captures, route);
                if let Some(function) = self.function(&dest) {
                    let outcome = OutputOutcome::Function(function);
                    return done(OutputResolution { outcome, headers: walk.headers });
                }
                walk.current = dest.split('?').next().unwrap_or(&dest).to_owned();
                if let Some(found) = self.found(&walk.current, exists).filter(|_| walk.checked) {
                    return done(self.hit(found, method, &walk.current, walk.headers));
                }
            }
        }
        match self.found(&walk.current, exists).filter(|_| !walk.checked) {
            Some(found) => done(self.hit(found, method, &walk.current, walk.headers)),
            None => {
                let outcome = self.error_page(&walk.current, exists).unwrap_or(OutputOutcome::NotFound);
                done(OutputResolution { outcome, headers: walk.headers })
            }
        }
    }

    /// The page the first `error` route matching `path` names, when the build has that file.
    fn error_page(&self, path: &str, exists: &impl Fn(&str) -> bool) -> Option<OutputOutcome> {
        let (route, captures) = self.routes.iter().filter(|r| r.phase == Phase::Error).find_map(|route| {
            let Matched::Captured(captures) = route.matched(path) else { return None };
            Some((route, captures))
        })?;
        let dest = fill(route.entry.dest.as_deref()?, &captures, route);
        let file = format!("/{}", dest.split('?').next().unwrap_or(&dest).trim_start_matches('/'));
        let status = route.entry.status.unwrap_or(404);
        exists(&file).then_some(OutputOutcome::ErrorPage { file, status })
    }
}

/// `route`'s headers, each with what its source captured filled in, as Vercel fills them (a redirect's `Location`
/// among them, which the router sends with the rest).
fn filled_headers<'a>(
    route: &'a Compiled,
    captures: Option<&'a fancy_regex::Captures<'_, str>>,
) -> impl Iterator<Item = (String, String)> + 'a {
    let fill = move |value: &str| captures.map_or_else(|| value.to_owned(), |c| fill(value, c, route));
    route.entry.headers.iter().map(move |(name, value)| (name.clone(), fill(value)))
}

/// What a matching route ends on by itself: a redirect, or a status with no destination.
fn ends(route: &Compiled, captures: &fancy_regex::Captures<'_, str>) -> Option<OutputOutcome> {
    let status = route.entry.status?;
    let location = route.entry.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location"));
    if let Some((_, location)) = location {
        let location = fill(location, captures, route);
        return Some(OutputOutcome::Redirect { location, status });
    }
    route.entry.dest.is_none().then_some(OutputOutcome::Status(status))
}

#[path = "build_output_found.rs"]
mod found;

#[cfg(test)]
#[path = "build_output_tests.rs"]
mod tests;
