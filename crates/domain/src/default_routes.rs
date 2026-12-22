//! What a static site's preset routes on Vercel, where its build leaves files and no routes of its own: Vercel's
//! `defaultRoutes` (decision 0146). Headers for some paths, paths left not found, and the page every other path
//! falls back to. They are merged with the deploy's own routes as Vercel merges a builder's routes with a
//! project's: the headers beneath the deploy's own, the rest after its files, its rewrites and its functions.

use fancy_regex::Regex;
use serde::{Deserialize, Serialize};

use crate::canonical_path::{self, CanonicalPath};
use crate::route_pattern::PatternError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultRoutes {
    /// Headers for every path each regular expression matches, whatever answers it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<PathHeaders>,
    /// Paths no file, rewrite or function takes that stay not found (Create React App's `/static/`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_found: Vec<String>,
    /// What every other path no file, rewrite or function takes is answered with: a single-page app's `/index.html`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Fallback>,
}

/// Headers for the paths a regular expression matches, as Vercel's routes write it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathHeaders {
    pub src: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fallback {
    pub page: String,
    /// Headers for an answer the fallback gives, and for no other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
}

/// The routes compiled once, for every request.
#[derive(Debug, Clone)]
pub(crate) struct Compiled {
    headers: Vec<(Regex, Vec<(String, String)>)>,
    not_found: Vec<Regex>,
    fallback: Option<Fallback>,
}

impl DefaultRoutes {
    pub(crate) fn compile(&self) -> Result<Compiled, PatternError> {
        Ok(Compiled {
            headers: self
                .headers
                .iter()
                .map(|h| Ok((pattern(&h.src)?, h.headers.clone())))
                .collect::<Result<_, _>>()?,
            not_found: self.not_found.iter().map(|src| pattern(src)).collect::<Result<_, _>>()?,
            fallback: self.fallback.clone(),
        })
    }
}

impl Compiled {
    /// The headers for this path, in the order the preset gives them.
    pub(crate) fn headers<'a>(
        &'a self,
        path: &'a CanonicalPath,
    ) -> impl Iterator<Item = (String, String)> + 'a {
        self.headers
            .iter()
            .filter(move |(re, _)| matches(re, path))
            .flat_map(|(_, pairs)| pairs.iter().cloned())
    }

    /// The page a path that nothing else took falls back to, and the headers that answer carries; none for a path
    /// the preset leaves not found.
    pub(crate) fn fallback(&self, path: &CanonicalPath) -> Option<&Fallback> {
        if self.not_found.iter().any(|re| matches(re, path)) {
            return None;
        }
        self.fallback.as_ref()
    }
}

fn matches(re: &Regex, path: &CanonicalPath) -> bool {
    re.is_match(path.as_str()).unwrap_or(false)
}

/// `src` over the whole path, as Vercel matches a route's.
fn pattern(src: &str) -> Result<Regex, PatternError> {
    let start = if src.starts_with('^') { "" } else { "^" };
    let end = if src.ends_with('$') { "" } else { "$" };
    crate::deploy_regex::compile(&format!("{start}{}{end}", canonical_path::pattern(src)))
        .map_err(|e| PatternError::Invalid { pattern: src.to_owned(), problem: e.to_string() })
}

#[cfg(test)]
#[path = "default_routes_tests.rs"]
mod tests;
