//! What stops a deploy of a `vercel.json`, found as a deploy finds it: each key read by the deploy's own reader, then
//! the routes compiled as the router does (`resolve_config`, in the application). It is said in the deploy's words,
//! without a value that may be private.

use serde_json::{Map, Value};
use weft_domain::{
    Conditions, ConfigKind, ConfigWarning, DeploySpec, HeaderRule, PathPattern, PatternError, RouteTable,
    shown_name,
};
use weft_ports::ConfigError;

use super::notes::{FeatureNote, note};
use crate::apply;
use crate::json::FILE;
use crate::transforms::UNKNOWN_TEST;

/// The most work a report does on a file's route patterns, about half a second. Anyone may ask for a report, and
/// 64 KB of `(\w{100})` takes a minute to compile.
const MOST_WORK: usize = 50_000;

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
        match left.checked_sub(work(&source, &when)) {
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

/// The note of a refusal, its message as long as a deploy's warnings may be.
fn refused(key: &str, message: &str) -> FeatureNote {
    note(&[key], &ConfigWarning::new(FILE, key, message).message, None)
}

/// How much work it is to compile a route, one for about 10 microseconds of it, and never too little.
fn work(source: &str, when: &Conditions) -> usize {
    let values = when.has.iter().chain(&when.missing).filter_map(|condition| condition.value.as_deref());
    values.map(pattern_work).fold(source_work(source), usize::saturating_add)
}

/// A source's parameters, and each of its groups as a pattern, a group ending where `PathPattern` ends it. One that
/// repeats (`*`, `+`) is compiled twice.
fn source_work(source: &str) -> usize {
    let (mut total, mut depth, mut group) = (0_usize, 0_usize, String::new());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' if depth == 1 => {
                let times = if matches!(chars.peek(), Some('*' | '+')) { 2 } else { 1 };
                let work = pattern_work(&std::mem::take(&mut group)).saturating_mul(times);
                total = total.saturating_add(work);
                depth = 0;
            }
            ')' => depth = depth.saturating_sub(1),
            ':' | '*' | '+' if depth == 0 => total = total.saturating_add(2),
            _ => {}
        }
        let escaped = if c == '\\' { chars.next() } else { None };
        if depth > 0 {
            group.push(c);
            group.extend(escaped);
        }
    }
    total.saturating_add(pattern_work(&group))
}

/// Each character of a regular expression, a class of letters (`\w`, `\p{L}`) as 50, times every number in it when it
/// counts anything (`{100}`): a count repeats what it follows, and one inside another multiplies.
fn pattern_work(pattern: &str) -> usize {
    let (mut once, mut chars) = (0_usize, pattern.chars());
    while let Some(c) = chars.next() {
        once += match (c, if c == '\\' { chars.next() } else { None }) {
            (_, Some(class)) if class.is_alphanumeric() && !"dDsSbB".contains(class) => 50,
            (_, Some(_)) => 5,
            _ => 1,
        };
    }
    if !pattern.contains('{') {
        return once;
    }
    let numbers = pattern.split(|c: char| !c.is_ascii_digit()).filter(|digits| !digits.is_empty());
    let counts = numbers.map(|digits| digits.parse().unwrap_or(usize::MAX).max(1));
    counts.fold(once, usize::saturating_mul)
}

#[cfg(test)]
#[path = "compatibility_refusal_tests.rs"]
mod tests;
