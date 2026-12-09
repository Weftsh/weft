//! The variables a route lists in `env`, filled as `$NAME` where it sends a request (decision 0154): a vercel.json
//! rewrite's or redirect's destination, a build output route's destination and headers, and a transform's arguments.
//! The router is handed only the values of the names a deploy's routes list (`DeploySpec::route_env`); a route fills
//! only the names it lists itself, in the same pass as what it captured, so a visitor's value is never read for a
//! variable's name. A name listed and not set is left as written, as Vercel leaves it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::{DeploySpec, OutputRoute};

impl DeploySpec {
    /// Of `values` (what a running app is given), those the deploy's routes list: all the router is handed.
    #[must_use]
    pub fn route_env(&self, values: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let rewrites = self.rewrites.iter().flat_map(|r| &r.env);
        let redirects = self.redirects.iter().flat_map(|r| &r.env);
        let entries = self.output.iter().flat_map(|output| &output.routes).filter_map(|route| match route {
            OutputRoute::Route(entry) => Some(entry),
            OutputRoute::Phase(_) => None,
        });
        let routes = entries.clone().flat_map(|entry| &entry.env);
        let transforms = entries.flat_map(|entry| &entry.transforms).flat_map(|transform| &transform.env);
        let listed = rewrites.chain(redirects).chain(routes).chain(transforms);
        listed
            .filter(|name| sayable(name))
            .filter_map(|name| Some((name.clone(), values.get(name)?.clone())))
            .collect()
    }
}

/// Whether `$` can say `name`: a letter or `_`, then letters, digits and `_`.
#[must_use]
pub fn sayable(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Of `values`, those `names` lists that `$` can say, longest name first, as a fill tries them.
pub(crate) fn listed(names: &[String], values: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = names
        .iter()
        .filter(|name| sayable(name))
        .filter_map(|name| Some((name.clone(), values.get(name)?.clone())))
        .collect();
    found.sort_by(|(a, _), (b, _)| Reverse(a.len()).cmp(&Reverse(b.len())).then_with(|| a.cmp(b)));
    found.dedup_by(|(a, _), (b, _)| a == b);
    found
}

/// The variable of `env` (longest first) that `after` (the text after a `$`) starts with.
pub(crate) fn variable<'e>(after: &str, env: &'e [(String, String)]) -> Option<&'e (String, String)> {
    env.iter().find(|(name, _)| after.starts_with(name.as_str()))
}

#[cfg(test)]
#[path = "route_env_tests.rs"]
mod tests;
