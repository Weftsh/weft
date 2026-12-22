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

use crate::{CanonicalPath, OutputCondition, Seen, Transform};
use check::{Compiled, Matched};
use fill::{ends, fill, filled_headers};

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
    /// What the route does to the request and the response as it matches (decision 0149).
    #[serde(default)]
    pub transforms: Vec<Transform>,
    /// What the request must hold for the route to match, and what it must not (decision 0150).
    #[serde(default)]
    pub has: Vec<OutputCondition>,
    #[serde(default)]
    pub missing: Vec<OutputCondition>,
    /// The variables `$NAME` in its destination and headers may name, filled from the project's (decision 0154).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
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
    /// The functions that stop as soon as their visitor leaves (`supportsCancellation`), said in the same two places.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub cancels: std::collections::BTreeSet<String>,
    /// The bytes a request to a function may carry, for each whose project says so (decision 0233).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub body_limits: std::collections::BTreeMap<String, u64>,
    /// The functions with a `.prerender-config.json`, by path, whose answers the router keeps (decision 0148).
    #[serde(default)]
    pub prerenders: std::collections::BTreeMap<String, crate::Prerender>,
    /// The functions whose `.vc-config.json` gives them to Bun (`runtime: "bun1.x"`), which run on Bun (decision 0159).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bun: Vec<String>,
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
    /// Another site: the `http` or `https` URL a route's `dest` names, asked for with the walk's query over its own.
    Elsewhere(String),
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
    /// The query a function is given: the visitor's, as the routes' transforms left it, with what their destinations
    /// added under it.
    pub query: Option<String>,
    /// The path a function is given in place of the visitor's: one the middleware rewrote to, or a transform set.
    pub path: Option<String>,
    /// The routes' transforms of the request's headers and the response's, in the order they matched.
    pub transforms: Vec<Transform>,
}

/// Where a walk through the routes stands: the route it goes on from, and what the routes before it did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    next: usize,
    headers: Vec<(String, String)>,
    /// The path the routes match, in the one spelling they and the build's files are read by.
    current: CanonicalPath,
    stopped_in: Option<usize>,
    checked: bool,
    changes: query::Changes,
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

/// The routes, compiled once per deployment.
pub struct OutputRoutes {
    routes: Vec<Compiled>,
    /// Each function by the path it answers, with its name.
    functions: Vec<(CanonicalPath, String)>,
    overrides: Vec<found::Overridden>,
    prerenders: std::collections::BTreeMap<String, crate::Prerender>,
}

impl std::fmt::Debug for OutputRoutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputRoutes").field("routes", &self.routes.len()).finish_non_exhaustive()
    }
}

impl BuildOutput {
    /// Compiles every route. A pattern the router cannot read (a source's, a condition's) is named in the error list
    /// and its route left out, unless it names middleware, which then runs regardless: it is never stepped around.
    pub fn compile(&self) -> (OutputRoutes, Vec<String>) {
        self.compile_with(&std::collections::BTreeMap::new())
    }

    /// `compile`, with the values of the variables the routes list (`DeploySpec::route_env`) to fill (decision 0154).
    pub fn compile_with(
        &self,
        env: &std::collections::BTreeMap<String, String>,
    ) -> (OutputRoutes, Vec<String>) {
        let (mut index, mut phase, mut routes, mut skipped) = (0, Phase::Main, Vec::new(), Vec::new());
        for route in &self.routes {
            match route {
                OutputRoute::Phase(handle) => (index, phase) = (index + 1, Phase::named(handle)),
                OutputRoute::Route(entry) => {
                    routes.extend(check::compiled((index, phase), entry, env, &mut skipped));
                }
            }
        }
        let functions = self.functions.iter().map(|name| (CanonicalPath::of(name), name.clone())).collect();
        let overrides = self.overrides.iter().map(found::Overridden::of).collect();
        (OutputRoutes { routes, functions, overrides, prerenders: self.prerenders.clone() }, skipped)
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
        let path = CanonicalPath::of(dest.split('?').next().unwrap_or(dest));
        let wanted = if path.as_str() == "/" { "/index" } else { path.as_str() };
        self.functions.iter().find(|(at, _)| at.as_str() == wanted).map(|(_, name)| name.clone())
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

    /// Walks the routes for `path` (with the visitor's query after a `?`, if any), asked for with `method`, until it
    /// ends up somewhere or a route asks for the build's middleware. However the visitor wrote it, the routes and
    /// `exists` read it in its one spelling (`CanonicalPath`).
    pub fn begin(&self, method: &str, path: &str, exists: impl Fn(&str) -> bool) -> OutputStep {
        self.begin_seen(method, path, Seen::default(), exists)
    }

    /// `begin`, with the host and headers the routes' conditions read (decision 0150).
    pub fn begin_seen(
        &self,
        method: &str,
        path: &str,
        seen: Seen,
        exists: impl Fn(&str) -> bool,
    ) -> OutputStep {
        let (current, query) = path.split_once('?').map_or((path, None), |(path, query)| (path, Some(query)));
        let query = query.filter(|query| !query.is_empty()).map(str::to_owned);
        let changes = query::Changes { query, seen, ..query::Changes::default() };
        self.walk(Walk { current: CanonicalPath::of(current), changes, ..Walk::default() }, method, &exists)
    }

    /// Goes on from where the middleware was called, at the path it rewrote to if it did, whose query becomes the
    /// request's.
    pub fn resume(
        &self,
        mut walk: Walk,
        method: &str,
        rewrite: Option<&str>,
        exists: impl Fn(&str) -> bool,
    ) -> OutputStep {
        if let Some(rewrite) = rewrite {
            let (path, query) = rewrite.split_once('?').map_or((rewrite, None), |(p, q)| (p, Some(q)));
            (walk.current, walk.changes.path) = (CanonicalPath::of(path), Some(path.to_owned()));
            walk.changes.query = query.filter(|query| !query.is_empty()).map(str::to_owned);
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
                    return done(self.hit(found, method, walk));
                }
            }
            let stopped = walk.stopped_in == Some(route.index);
            if matches!(route.phase, Phase::Hit | Phase::Error) || stopped || !route.allows(method) {
                continue;
            }
            let captures = match route.matched(&walk.current, &walk.changes) {
                Matched::No => continue,
                Matched::Captured(captures) => Some(captures),
                Matched::Everything => None,
            };
            walk.headers.extend(filled_headers(route, captures.as_ref()));
            walk.changes.transform(fill::filled_transforms(route, captures.as_ref()));
            if !route.entry.continue_after {
                walk.stopped_in = Some(route.index);
            }
            if let Some(function) = &route.entry.middleware {
                return OutputStep::Middleware { function: function.clone(), walk };
            }
            // Only a middleware route matches with nothing captured, and it has gone to its middleware.
            let Some(captures) = captures else { continue };
            if let Some(outcome) = ends(route, &captures) {
                return done(walk.resolved(outcome));
            }
            if let Some(dest) = &route.entry.dest {
                let dest = fill(dest, Some(&captures), route, &route.env);
                // Another site's address ends the walk, whatever its route says of going on, as on Vercel.
                if let Some(url) = dest.elsewhere() {
                    walk.add_query(url.split('#').next().unwrap_or_default());
                    return done(walk.resolved(OutputOutcome::Elsewhere(url)));
                }
                let dest = dest.into_text();
                walk.add_query(&dest);
                if let Some(function) = self.function(&dest) {
                    return done(walk.resolved(OutputOutcome::Function(function)));
                }
                walk.current = CanonicalPath::of(dest.split('?').next().unwrap_or(&dest));
                if let Some(found) = self.found(&walk.current, exists).filter(|_| walk.checked) {
                    return done(self.hit(found, method, walk));
                }
            }
        }
        match self.found(&walk.current, exists).filter(|_| !walk.checked) {
            Some(found) => done(self.hit(found, method, walk)),
            None => {
                let outcome = self.error_page(&walk, exists).unwrap_or(OutputOutcome::NotFound);
                done(walk.resolved(outcome))
            }
        }
    }

    /// The page the first `error` route matching where `walk` ended names, when the build has that file.
    fn error_page(&self, walk: &Walk, exists: &impl Fn(&str) -> bool) -> Option<OutputOutcome> {
        let (route, captures) = self.routes.iter().filter(|r| r.phase == Phase::Error).find_map(|route| {
            let Matched::Captured(captures) = route.matched(&walk.current, &walk.changes) else {
                return None;
            };
            Some((route, captures))
        })?;
        let dest = fill(route.entry.dest.as_deref()?, Some(&captures), route, &route.env).into_text();
        let file = format!("/{}", dest.split('?').next().unwrap_or(&dest).trim_start_matches('/'));
        let status = route.entry.status.unwrap_or(404);
        exists(&file).then_some(OutputOutcome::ErrorPage { file, status })
    }
}

#[path = "build_output_check.rs"]
mod check;
#[path = "build_output_fill.rs"]
mod fill;
#[path = "build_output_found.rs"]
mod found;
#[path = "build_output_query.rs"]
mod query;

#[cfg(test)]
#[path = "build_output_tests.rs"]
mod tests;
