//! High-level redirects and rewrites, and a trailing slash, as Build Output routes: what Vercel's routing-utils
//! (`getTransformedRoutes`) writes for them, which Gatsby's builder puts in `.vercel/output/config.json` (decision
//! 0147). In order: the trailing slash's redirects (with `/.well-known` left alone), the redirects, then the
//! filesystem, then the rewrites, each checking the filesystem again where it leads.
//!
//! A source is read as path-to-regexp reads it (`route_pattern`). Where one is not a pattern Vercel reads (`/app/*`:
//! a `*` with no parameter before it), Vercel keeps what it had written before that list and leaves the rest out,
//! that list included: so does this, and says which source it was.

use crate::build_output::{OutputRoute, RouteEntry};
use crate::route_pattern::{Captures, PathPattern, fill};

/// Send the browser on: `permanent` is 308 or 307; with neither, `status`, or 308.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighRedirect {
    pub source: String,
    pub destination: String,
    pub permanent: Option<bool>,
    pub status: Option<u16>,
}

/// Serve what `destination` serves, at `source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighRewrite {
    pub source: String,
    pub destination: String,
}

/// The routes, and the source that stopped them, when one did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transformed {
    pub routes: Vec<OutputRoute>,
    pub refused: Option<RefusedSource>,
}

/// A source Vercel's routing refuses, named with why, and so what it leaves out: Vercel checks a list's every source
/// before it writes any, so a redirect's leaves out every redirect and rewrite, a rewrite's every rewrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusedSource {
    Redirect(String),
    Rewrite(String),
}

/// The routes for a trailing slash (`Some(true)`: always one; `Some(false)`: never), then `redirects`, then
/// `rewrites`.
pub fn transformed(
    trailing_slash: Option<bool>,
    redirects: &[HighRedirect],
    rewrites: &[HighRewrite],
) -> Transformed {
    let mut routes = trailing_slash.map(trailing).unwrap_or_default();
    match redirects.iter().map(redirect).collect::<Result<Vec<_>, _>>() {
        Ok(written) => routes.extend(written),
        Err(refused) => return Transformed { routes, refused: Some(RefusedSource::Redirect(refused)) },
    }
    match rewrites.iter().map(rewrite).collect::<Result<Vec<_>, _>>() {
        Ok(written) => {
            routes.push(OutputRoute::Phase("filesystem".to_owned()));
            routes.extend(written);
            Transformed { routes, refused: None }
        }
        Err(refused) => Transformed { routes, refused: Some(RefusedSource::Rewrite(refused)) },
    }
}

fn entry(src: &str) -> RouteEntry {
    RouteEntry { src: src.to_owned(), ..RouteEntry::default() }
}

fn moved(src: &str, location: &str, status: u16) -> OutputRoute {
    let headers = vec![("Location".to_owned(), location.to_owned())];
    OutputRoute::Route(RouteEntry { headers, status: Some(status), ..entry(src) })
}

/// What routing-utils' `convertTrailingSlash` writes, with 308s.
fn trailing(always: bool) -> Vec<OutputRoute> {
    if !always {
        return vec![moved("^/(.*)\\/$", "/$1", 308)];
    }
    vec![
        OutputRoute::Route(entry("^/\\.well-known(?:/.*)?$")),
        moved("^/((?:[^/]+/)*[^/\\.]+)$", "/$1/", 308),
        moved("^/((?:[^/]+/)*[^/]+\\.\\w+)/$", "/$1", 308),
    ]
}

fn redirect(redirect: &HighRedirect) -> Result<OutputRoute, String> {
    let pattern = read(&redirect.source)?;
    let status = match redirect.permanent {
        Some(true) => 308,
        Some(false) => 307,
        None => redirect.status.unwrap_or(308),
    };
    Ok(moved(pattern.regex(), &dollars(&redirect.destination, &pattern, false), status))
}

fn rewrite(rewrite: &HighRewrite) -> Result<OutputRoute, String> {
    let pattern = read(&rewrite.source)?;
    let dest = dollars(&rewrite.destination, &pattern, true);
    Ok(OutputRoute::Route(RouteEntry { dest: Some(dest), ..entry(pattern.regex()) }))
}

/// `source` compiled, unless path-to-regexp would refuse it: a modifier (`*`, `+`, `?`) that follows neither a
/// `:name` nor a `(...)`, which Weft's reading would take as the character itself.
fn read(source: &str) -> Result<PathPattern, String> {
    let refused = |why: &str| format!("`{source}` ({why})");
    let (mut chars, mut after_parameter) = (source.chars().peekable(), false);
    while let Some(c) = chars.next() {
        let is_name = |n: &char| n.is_ascii_alphanumeric() || *n == '_';
        after_parameter = match c {
            '\\' => {
                chars.next();
                false
            }
            ':' if chars.peek().is_some_and(is_name) => {
                while chars.next_if(is_name).is_some() {}
                true
            }
            '(' => {
                let mut depth = 1_u32;
                while depth > 0 {
                    match chars.next() {
                        Some('\\') => {
                            chars.next();
                        }
                        Some('(') => depth += 1,
                        Some(')') => depth -= 1,
                        Some(_) => {}
                        None => break,
                    }
                }
                true
            }
            '*' | '+' | '?' if !after_parameter => {
                return Err(refused(&format!("a `{c}` with no parameter before it")));
            }
            _ => false,
        };
    }
    PathPattern::parse(source).map_err(|error| refused(&error.to_string()))
}

/// `destination` with each of the source's `:name`s as the `$n` of its group, a modifier after it dropped, as
/// routing-utils' `replaceSegments` writes it. A rewrite whose path uses none of them gets each named one its
/// query does not already have, as `name=$n`.
fn dollars(destination: &str, pattern: &PathPattern, rewrite: bool) -> String {
    let names: Vec<Option<&str>> = pattern.names().collect();
    let dollar = |i: usize| format!("${}", i + 1);
    let captures = Captures {
        named: names.iter().enumerate().filter_map(|(i, n)| n.map(|n| (n.to_owned(), dollar(i)))).collect(),
        positional: (0..names.len()).map(dollar).collect(),
    };
    let mut out = fill(destination, &captures);
    let path = destination.split('?').next().unwrap_or(destination);
    if !rewrite || captures.named.keys().any(|name| uses(path, name)) {
        return out;
    }
    let query = out.split_once('?').map(|(_, query)| query.to_owned()).unwrap_or_default();
    let has = |name: &str| query.split('&').any(|pair| pair.split('=').next() == Some(name));
    let added: Vec<String> = (names.iter().enumerate())
        .filter_map(|(i, name)| name.filter(|name| !has(name)).map(|name| format!("{name}={}", dollar(i))))
        .collect();
    if !added.is_empty() {
        let joiner = if out.contains('?') { '&' } else { '?' };
        out = format!("{out}{joiner}{}", added.join("&"));
    }
    out
}

/// Whether `path` names `:name`, and not a longer name that starts with it.
fn uses(path: &str, name: &str) -> bool {
    let wanted = format!(":{name}");
    let after = |at: usize| path.get(at + wanted.len()..).unwrap_or_default();
    path.match_indices(&wanted)
        .any(|(at, _)| !after(at).starts_with(|n: char| n.is_ascii_alphanumeric() || n == '_'))
}

#[cfg(test)]
#[path = "vercel_routes_tests.rs"]
mod tests;
