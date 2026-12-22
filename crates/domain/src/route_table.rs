//! A `DeploySpec`'s routes, compiled once and applied to each request in Vercel's order: headers, then the
//! `cleanUrls` and `trailingSlash` redirects, then the deploy's redirects (first match wins), then the
//! filesystem (a file that exists is served as it is, and a function in `api/` at its own path is called), then
//! rewrites (first match wins), then the routes of the functions in `api/` (decision 0135), then what the preset
//! of a static site routes a path nothing else took to (decision 0146).
//!
//! `has` and `missing` conditions match a header (by its name in any case), a cookie or a query parameter (by its
//! decoded name), or the host, and, when given, its value: a regular expression over the whole value, or tests it
//! passes, as a build output's do (decision 0151). A value a pattern cannot judge in time never makes a route apply.
//! What the `has` conditions bind fills `:name` in the route's destination, over a segment of the same name, and in
//! its headers' names and values once anything is captured by name (decision 0152). A rewrite whose destination's path,
//! host and fragment say none of its parameters has them added to its query, and the visitor's query goes over its
//! destination's (decision 0153). A rewrite's or redirect's destination fills each `$NAME` its `env` lists from the
//! project's variables it was compiled with (decision 0154).

use crate::api_routes::{ApiRoutes, merge_query};
use crate::condition_check::{Check, Judged};
use crate::default_routes::Compiled as Defaults;
use crate::deploy_spec::{Conditions, DeploySpec, RouteCondition, UrlStyle};
use crate::route_pattern::{PathPattern, PatternError, fill, fill_with};
use crate::url_style::canonical_path;
use crate::{CanonicalPath, ConditionField};
use std::collections::BTreeMap;

/// The parts of a request that routes can look at. Header names are lowercase, and the path is as the visitor wrote
/// it: `resolve` reads it in the one spelling every rule and file is held to.
#[derive(Debug, Clone, Copy)]
pub struct RouteRequest<'a> {
    pub path: &'a str,
    pub host: &'a str,
    pub headers: &'a [(String, String)],
    pub cookies: &'a [(String, String)],
    pub query: &'a [(String, String)],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteOutcome {
    Redirect {
        location: String,
        status: u16,
    },
    /// Serve this path (from `/`), or the URL the deploy itself names, instead; the browser's URL does not change.
    Rewrite {
        destination: String,
    },
    /// Serve the requested path as it is.
    Serve,
    /// Call this function in `api/` with the request's own path, and its query with `query` added over it.
    Function {
        name: String,
        query: Option<String>,
    },
    /// Nothing answers: a path under `/api` that no function takes.
    NotFound,
}

/// A request as the routes read it: its path in its one spelling, and nothing here holds the other.
struct Asked<'a> {
    path: CanonicalPath,
    host: &'a str,
    headers: &'a [(String, String)],
    cookies: &'a [(String, String)],
    query: &'a [(String, String)],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// Headers to add to the response, in rule order.
    pub headers: Vec<(String, String)>,
    pub outcome: RouteOutcome,
}

#[derive(Debug, Clone)]
struct Matcher {
    pattern: PathPattern,
    has: Vec<Check>,
    missing: Vec<Check>,
    /// The variables its destination fills, longest name first. Debug shows only their names.
    env: Listed,
}

/// Values of the variables a route lists, kept out of `Debug`.
#[derive(Clone, Default)]
struct Listed(Vec<(String, String)>);

impl std::fmt::Debug for Listed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.0.iter().map(|(name, _)| name)).finish()
    }
}

#[derive(Debug, Clone)]
pub struct RouteTable {
    url_style: UrlStyle,
    headers: Vec<(Matcher, Vec<(String, String)>)>,
    redirects: Vec<(Matcher, String, u16)>,
    rewrites: Vec<(Matcher, String)>,
    api: Option<ApiRoutes>,
    defaults: Option<Defaults>,
}

impl RouteTable {
    pub fn compile(spec: &DeploySpec) -> Result<Self, PatternError> {
        Self::compile_with(spec, &BTreeMap::new())
    }

    /// `compile`, with the values of the variables the routes list (`DeploySpec::route_env`) to fill.
    pub fn compile_with(spec: &DeploySpec, env: &BTreeMap<String, String>) -> Result<Self, PatternError> {
        let listed = |names: &[String]| Listed(crate::route_env::listed(names, env));
        Ok(Self {
            url_style: spec.url_style.clone(),
            headers: spec
                .headers
                .iter()
                .map(|h| Ok((matcher(&h.source, &h.when, Listed::default())?, h.headers.clone())))
                .collect::<Result<_, PatternError>>()?,
            redirects: spec
                .redirects
                .iter()
                .map(|r| Ok((matcher(&r.source, &r.when, listed(&r.env))?, r.destination.clone(), r.status)))
                .collect::<Result<_, PatternError>>()?,
            rewrites: spec
                .rewrites
                .iter()
                .map(|r| {
                    let matcher = matcher(&r.source, &r.when, listed(&r.env))?;
                    let destination = with_unused(&r.destination, &matcher.parameters());
                    Ok((matcher, destination))
                })
                .collect::<Result<_, PatternError>>()?,
            api: spec.api_functions().map(|api| ApiRoutes::compile(api, spec.url_style.clean_urls)),
            defaults: spec.build.default_routes.as_ref().map(|routes| routes.compile()).transpose()?,
        })
    }

    /// What answers `request`; `file_exists` is asked with paths in their one spelling (`CanonicalPath`).
    pub fn resolve(&self, request: &RouteRequest<'_>, file_exists: impl Fn(&str) -> bool) -> Resolution {
        let &RouteRequest { path, host, headers, cookies, query } = request;
        let request = &Asked { path: CanonicalPath::of(path), host, headers, cookies, query };
        let mut outcome = self.outcome(request, &file_exists);
        // The preset's headers first, so the deploy's own replace any of the same name.
        let mut headers: Vec<(String, String)> =
            self.defaults.iter().flat_map(|defaults| defaults.headers(&request.path)).collect();
        let missed = outcome == RouteOutcome::Serve && !file_exists(request.path.as_str());
        if let Some(fallback) =
            self.defaults.as_ref().and_then(|d| d.fallback(&request.path)).filter(|_| missed)
        {
            outcome = RouteOutcome::Rewrite { destination: fallback.page.clone() };
            headers.extend(fallback.headers.iter().cloned());
        }
        for (matcher, pairs) in &self.headers {
            let Some(captures) = matcher.applies(request) else { continue };
            // As Vercel compiles a header rule: only one with a name to fill has anything filled.
            let filled =
                |text: &str| if captures.named.is_empty() { text.to_owned() } else { fill(text, &captures) };
            headers.extend(pairs.iter().map(|(name, value)| (filled(name), filled(value))));
        }
        Resolution { headers, outcome }
    }

    fn outcome(&self, request: &Asked<'_>, file_exists: impl Fn(&str) -> bool) -> RouteOutcome {
        if let Some(location) = canonical_path(&request.path, &self.url_style) {
            return RouteOutcome::Redirect { location, status: 308 };
        }
        let slash = self.url_style.trailing_slash == Some(true);
        if let Some(location) = self.api.as_ref().and_then(|api| api.clean_redirect(&request.path, slash)) {
            return RouteOutcome::Redirect { location, status: 308 };
        }
        for (matcher, destination, status) in &self.redirects {
            if let Some(captures) = matcher.applies(request) {
                let location = fill_with(destination, &captures, &matcher.env.0).into_location();
                return RouteOutcome::Redirect { location, status: *status };
            }
        }
        if file_exists(request.path.as_str()) {
            return RouteOutcome::Serve;
        }
        let Some(api) = &self.api else { return self.rewritten(request).unwrap_or(RouteOutcome::Serve) };
        if let Some(hit) = api.at(&request.path) {
            return RouteOutcome::Function { name: hit.name, query: None };
        }
        if let Some(rewritten) = self.rewritten(request) {
            let RouteOutcome::Rewrite { destination } = &rewritten else { return rewritten };
            let (path, query) =
                destination.split_once('?').map_or((destination.as_str(), None), |(p, q)| (p, Some(q)));
            // A rewrite to a function calls it, unless a file is there: the filesystem comes first.
            let path = CanonicalPath::of(path);
            let missed = !file_exists(path.as_str());
            let called = missed.then(|| api.at(&path).or_else(|| api.routed(&path))).flatten();
            // The router adds `query` over the visitor's: the destination's part leaves out what the visitor names.
            let under = query.map(|query| unnamed_by(query, request.query));
            return match called {
                Some(hit) => RouteOutcome::Function {
                    name: hit.name,
                    query: merge_query(under.as_deref().filter(|q| !q.is_empty()), hit.query.as_deref()),
                },
                None => rewritten,
            };
        }
        match api.routed(&request.path) {
            Some(hit) => RouteOutcome::Function { name: hit.name, query: hit.query },
            None if ApiRoutes::reserved(&request.path) && !api.rest_to_app() => RouteOutcome::NotFound,
            None => RouteOutcome::Serve,
        }
    }

    /// The first rewrite that applies. A request carries no fragment, so the destination asks for none.
    fn rewritten(&self, request: &Asked<'_>) -> Option<RouteOutcome> {
        self.rewrites.iter().find_map(|(matcher, destination)| {
            let captures = matcher.applies(request)?;
            let filled = fill_with(destination, &captures, &matcher.env.0).into_destination();
            let destination = filled.split_once('#').map_or(filled.as_str(), |(asked, _)| asked).to_owned();
            Some(RouteOutcome::Rewrite { destination })
        })
    }
}

fn matcher(source: &str, when: &Conditions, env: Listed) -> Result<Matcher, PatternError> {
    Ok(Matcher {
        env,
        pattern: PathPattern::parse(source)?,
        has: when.has.iter().map(|c| condition(source, c)).collect::<Result<_, _>>()?,
        missing: when.missing.iter().map(|c| condition(source, c)).collect::<Result<_, _>>()?,
    })
}

fn condition(source: &str, c: &RouteCondition) -> Result<Check, PatternError> {
    let field = match c.field.as_str() {
        "host" => ConditionField::Host,
        "header" => ConditionField::Header,
        "cookie" => ConditionField::Cookie,
        _ => ConditionField::Query,
    };
    Check::compile(field, c.key.clone(), c.tests.clone(), c.value.as_deref()).map_err(|(_, why)| {
        PatternError::Invalid { pattern: source.to_owned(), problem: format!("condition value: {why}") }
    })
}

impl Matcher {
    /// The names a destination can fill from this matcher: its source's segments, then what its conditions bind.
    fn parameters(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let bound = self.has.iter().flat_map(Check::binds);
        for name in self.pattern.names().flatten().map(str::to_owned).chain(bound) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// What the source captured and the `has` conditions bound, a later one's over an earlier one's and either's
    /// over a segment's, when the path matches and every condition says the route applies: each `has` holds and no
    /// `missing` does, and none could not judge the request.
    fn applies(&self, request: &Asked<'_>) -> Option<crate::route_pattern::Captures> {
        let mut captures = self.pattern.captures(&request.path)?;
        let holds = |check: &Check| check.judge(values(check, request));
        for check in &self.has {
            let Judged::Holds(bound) = holds(check) else { return None };
            captures.named.extend(bound);
        }
        self.missing.iter().all(|c| holds(c) == Judged::Not).then_some(captures)
    }
}

/// The values `request` holds for what `check` reads: the host, every header of its name in any case, every cookie
/// of its name, or every query parameter whose name decodes to it, decoded.
fn values(check: &Check, request: &Asked<'_>) -> Vec<String> {
    let key = check.key().unwrap_or_default();
    let named = |pairs: &[(String, String)], same: &dyn Fn(&str) -> bool| {
        pairs.iter().filter(|(name, _)| same(name)).map(|(_, value)| value.clone()).collect()
    };
    match check.field() {
        ConditionField::Host => vec![request.host.to_owned()],
        ConditionField::Header => named(request.headers, &|name| name.eq_ignore_ascii_case(key)),
        ConditionField::Cookie => named(request.cookies, &|name| name == key),
        ConditionField::Query => request
            .query
            .iter()
            .filter(|(name, _)| crate::transforms::decoded(name) == key)
            .map(|(_, value)| crate::transforms::decoded(value))
            .collect(),
    }
}

/// `destination` with each of `parameters` its query does not name added to it as `name=:name`, as Vercel adds a
/// rewrite's, unless its path, host or fragment says any of them.
fn with_unused(destination: &str, parameters: &[String]) -> String {
    let (rest, fragment) = destination.split_once('#').map_or((destination, None), |(r, f)| (r, Some(f)));
    let (base, query) = rest.split_once('?').map_or((rest, None), |(b, q)| (b, Some(q)));
    let said = said_names(base).chain(fragment.into_iter().flat_map(said_names)).collect::<Vec<_>>();
    if parameters.iter().any(|name| said.contains(&name.as_str())) {
        return destination.to_owned();
    }
    let query = query.filter(|query| !query.is_empty());
    let named =
        |name: &str| query.is_some_and(|q| q.split('&').any(|pair| pair.split('=').next() == Some(name)));
    let added = parameters.iter().filter(|name| !named(name)).map(|name| format!("{name}=:{name}"));
    let query = query.map(str::to_owned).into_iter().chain(added).collect::<Vec<_>>().join("&");
    if query.is_empty() {
        return destination.to_owned();
    }
    let fragment = fragment.map(|f| format!("#{f}")).unwrap_or_default();
    format!("{base}?{query}{fragment}")
}

/// The names `text` says as `:name`.
fn said_names(text: &str) -> impl Iterator<Item = &str> {
    text.split(':').skip(1).filter_map(|after| {
        let len = after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        after.get(..len).filter(|name| !name.is_empty())
    })
}

/// The pairs of `query` whose name `visitor`'s query does not hold, as sent.
fn unnamed_by(query: &str, visitor: &[(String, String)]) -> String {
    let name = |pair: &str| pair.split_once('=').map_or(pair, |(name, _)| name).to_owned();
    let held = |pair: &&str| visitor.iter().any(|(sent, _)| *sent == name(pair));
    query.split('&').filter(|pair| !pair.is_empty() && !held(pair)).collect::<Vec<_>>().join("&")
}

#[cfg(test)]
#[path = "route_table_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "route_table_bound_tests.rs"]
mod bound_tests;

#[cfg(test)]
#[path = "route_table_query_tests.rs"]
mod query_tests;
