//! A `DeploySpec`'s routes, compiled once and applied to each request in Vercel's order: headers, then the
//! `cleanUrls` and `trailingSlash` redirects, then the deploy's redirects (first match wins), then the
//! filesystem (a file that exists is served as it is), then rewrites (first match wins).
//!
//! `has` and `missing` conditions match a header, cookie or query parameter by key (and, when given, a
//! value that is a regular expression over the whole value), or the host.

use fancy_regex::Regex;

use crate::deploy_spec::{Conditions, DeploySpec, RouteCondition, UrlStyle};
use crate::route_pattern::{PathPattern, PatternError, fill};
use crate::url_style::canonical_path;

/// The parts of a request that routes can look at. Header names are lowercase.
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
    /// Serve this path (or URL) instead; the browser's URL does not change.
    Rewrite {
        destination: String,
    },
    /// Serve the requested path as it is.
    Serve,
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
    has: Vec<Condition>,
    missing: Vec<Condition>,
}

#[derive(Debug, Clone)]
struct Condition {
    field: String,
    key: Option<String>,
    value: Option<Regex>,
}

#[derive(Debug, Clone)]
pub struct RouteTable {
    url_style: UrlStyle,
    headers: Vec<(Matcher, Vec<(String, String)>)>,
    redirects: Vec<(Matcher, String, u16)>,
    rewrites: Vec<(Matcher, String)>,
}

impl RouteTable {
    pub fn compile(spec: &DeploySpec) -> Result<Self, PatternError> {
        Ok(Self {
            url_style: spec.url_style.clone(),
            headers: spec
                .headers
                .iter()
                .map(|h| Ok((matcher(&h.source, &h.when)?, h.headers.clone())))
                .collect::<Result<_, PatternError>>()?,
            redirects: spec
                .redirects
                .iter()
                .map(|r| Ok((matcher(&r.source, &r.when)?, r.destination.clone(), r.status)))
                .collect::<Result<_, PatternError>>()?,
            rewrites: spec
                .rewrites
                .iter()
                .map(|r| Ok((matcher(&r.source, &r.when)?, r.destination.clone())))
                .collect::<Result<_, PatternError>>()?,
        })
    }

    pub fn resolve(&self, request: &RouteRequest<'_>, file_exists: impl Fn(&str) -> bool) -> Resolution {
        let headers = self
            .headers
            .iter()
            .filter(|(m, _)| m.applies(request).is_some())
            .flat_map(|(_, pairs)| pairs.iter().cloned())
            .collect();
        let outcome = self.outcome(request, file_exists);
        Resolution { headers, outcome }
    }

    fn outcome(&self, request: &RouteRequest<'_>, file_exists: impl Fn(&str) -> bool) -> RouteOutcome {
        if let Some(location) = canonical_path(request.path, &self.url_style) {
            return RouteOutcome::Redirect { location, status: 308 };
        }
        for (matcher, destination, status) in &self.redirects {
            if let Some(captures) = matcher.applies(request) {
                return RouteOutcome::Redirect { location: fill(destination, &captures), status: *status };
            }
        }
        if file_exists(request.path) {
            return RouteOutcome::Serve;
        }
        for (matcher, destination) in &self.rewrites {
            if let Some(captures) = matcher.applies(request) {
                return RouteOutcome::Rewrite { destination: fill(destination, &captures) };
            }
        }
        RouteOutcome::Serve
    }
}

fn matcher(source: &str, when: &Conditions) -> Result<Matcher, PatternError> {
    Ok(Matcher {
        pattern: PathPattern::parse(source)?,
        has: when.has.iter().map(|c| condition(source, c)).collect::<Result<_, _>>()?,
        missing: when.missing.iter().map(|c| condition(source, c)).collect::<Result<_, _>>()?,
    })
}

fn condition(source: &str, c: &RouteCondition) -> Result<Condition, PatternError> {
    let value = c.value.as_ref().map(|v| Regex::new(&format!("^(?:{v})$"))).transpose().map_err(|e| {
        PatternError::Invalid { pattern: source.to_owned(), problem: format!("condition value: {e}") }
    })?;
    Ok(Condition { field: c.field.clone(), key: c.key.clone(), value })
}

impl Matcher {
    fn applies(&self, request: &RouteRequest<'_>) -> Option<crate::route_pattern::Captures> {
        let captures = self.pattern.captures(request.path)?;
        let all_present = self.has.iter().all(|c| c.holds(request));
        let none_present = !self.missing.iter().any(|c| c.holds(request));
        (all_present && none_present).then_some(captures)
    }
}

impl Condition {
    fn holds(&self, request: &RouteRequest<'_>) -> bool {
        let value_ok = |value: &str| self.value.as_ref().is_none_or(|re| re.is_match(value).unwrap_or(false));
        let pairs = match self.field.as_str() {
            "host" => return value_ok(request.host),
            "header" => request.headers,
            "cookie" => request.cookies,
            _ => request.query,
        };
        let header = self.field == "header";
        pairs.iter().any(|(k, v)| {
            let key_ok = self
                .key
                .as_deref()
                .is_some_and(|want| if header { k.eq_ignore_ascii_case(want) } else { k == want });
            key_ok && value_ok(v)
        })
    }
}

#[cfg(test)]
#[path = "route_table_tests.rs"]
mod tests;
