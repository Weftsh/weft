//! What stops a deploy of a `vercel.json`, found as a deploy finds it: each key read by the deploy's own reader, then
//! the routes compiled as the router does (`resolve_config`, in the application). It is said in the deploy's words,
//! without a value that may be private.

use serde_json::{Map, Value};
use weft_domain::{
    ConfigKind, ConfigWarning, DeploySpec, HeaderRule, PathPattern, PatternError, RouteTable, route_work,
    shown_name,
};
use weft_ports::ConfigError;

use super::notes::{FeatureNote, note};
use crate::apply;
use crate::json::FILE;
use crate::transforms::UNKNOWN_TEST;

/// The most work a report does on a file's route patterns, about half a second. Anyone may ask for a report, and
/// 64 KB of `(\w{100})` takes a minute to compile.
const MOST_WORK: usize = 500_000;

/// The refusal a deploy of these keys stops at, or else the key whose route patterns were too much to read, if any.
pub(super) fn read(keys: &Map<String, Value>) -> Result<Option<&'static str>, FeatureNote> {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    for (key, value) in keys {
        apply(&mut spec, key, value).map_err(|ConfigError::Invalid { message, .. }| {
            // The name of a test stands in a condition's value, so it may say what the value would.
            let named = message.split_once(UNKNOWN_TEST).map(|(before, _)| format!("{before}{UNKNOWN_TEST}"));
            refused(key, &named.unwrap_or(message))
        })?;
    }
    read_routes(spec)
}

/// Each route compiled alone, in the router's order, so that no more than one is held at a time.
fn read_routes(spec: DeploySpec) -> Result<Option<&'static str>, FeatureNote> {
    let headers = spec.headers.into_iter().map(|rule| ("headers", rule.source, rule.when));
    let redirects = spec.redirects.into_iter().map(|rule| ("redirects", rule.source, rule.when));
    let rewrites = spec.rewrites.into_iter().map(|rule| ("rewrites", rule.source, rule.when));
    let mut left = MOST_WORK;
    for (key, source, when) in headers.chain(redirects).chain(rewrites) {
        match left.checked_sub(route_work(&source, &when)) {
            Some(rest) => left = rest,
            None => return Ok(Some(key)),
        }
        let mut alone = DeploySpec::empty(ConfigKind::Vercel);
        alone.headers.push(HeaderRule { source: source.clone(), headers: Vec::new(), when });
        if RouteTable::compile(&alone).is_err() {
            let problem = match PathPattern::parse(&source) {
                Err(PatternError::Invalid { problem, .. }) => problem,
                // Why it cannot be read may quote the value.
                Ok(_) => "condition value: not a pattern Weft can read".to_owned(),
            };
            return Err(refused(key, &format!("`{}`: {problem}", shown_name(&source))));
        }
    }
    Ok(None)
}

/// The note of a refusal, its message as long as a deploy's warnings may be. It is never counted: what is counted are
/// the settings Weft does not support, and Weft supports this one.
fn refused(key: &str, message: &str) -> FeatureNote {
    let message = ConfigWarning::new(FILE, key, message).message;
    FeatureNote { counted: None, ..note(&[key], &message, None) }
}

#[cfg(test)]
#[path = "compatibility_refusal_tests.rs"]
mod tests;
