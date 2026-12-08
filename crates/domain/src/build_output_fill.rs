//! What a matching route fills in from what its source captured: its destination, its headers, its transforms'
//! arguments, and what it ends on by itself.

use super::{Compiled, OutputOutcome};
use crate::Transform;

/// `dest` with `$1`… and `$name` from what `route` captured.
pub(super) fn fill(dest: &str, captures: &fancy_regex::Captures<'_, str>, route: &Compiled) -> String {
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

/// `route`'s headers, each with what its source captured filled in, as Vercel fills them (a redirect's `Location`
/// among them, which the router sends with the rest).
pub(super) fn filled_headers<'a>(
    route: &'a Compiled,
    captures: Option<&'a fancy_regex::Captures<'_, str>>,
) -> impl Iterator<Item = (String, String)> + 'a {
    let fill = move |value: &str| captures.map_or_else(|| value.to_owned(), |c| fill(value, c, route));
    route.entry.headers.iter().map(move |(name, value)| (name.clone(), fill(value)))
}

/// What a matching route ends on by itself: a redirect, or a status with no destination.
pub(super) fn ends(route: &Compiled, captures: &fancy_regex::Captures<'_, str>) -> Option<OutputOutcome> {
    let status = route.entry.status?;
    let location = route.entry.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location"));
    if let Some((_, location)) = location {
        let location = fill(location, captures, route);
        return Some(OutputOutcome::Redirect { location, status });
    }
    route.entry.dest.is_none().then_some(OutputOutcome::Status(status))
}

/// `route`'s transforms, each argument with what its source captured filled in.
pub(super) fn filled_transforms(
    route: &Compiled,
    captures: Option<&fancy_regex::Captures<'_, str>>,
) -> Vec<Transform> {
    let fill = |value: &String| captures.map_or_else(|| value.clone(), |c| fill(value, c, route));
    route
        .entry
        .transforms
        .iter()
        .map(|t| Transform { args: t.args.iter().map(fill).collect(), ..t.clone() })
        .collect()
}
